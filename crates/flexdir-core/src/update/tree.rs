//! Folder tree and favorites. Spec 04 §8.
use crate::command::{self, Command};
use crate::effect::{CancelKey, Drive, Effect, IoRequest, Job, Owner, Reply, Slot, StoreRead};
use crate::location::Location;
use crate::msg::Target;
use crate::policy;
use crate::sort::natural_cmp;
use crate::state::{
    App, Children, Favorite, FollowUp, GroupKind, NodeId, RootsLoad, Scope, SidePanel, Tree,
    TreeNode,
};
use crate::text::{Name, WStr};
use crate::update::{io, nav, Env, Out};

pub const MIN_WIDTH: f32 = 120.0;
pub const MAX_WIDTH: f32 = 480.0;
pub const GROUP_LABEL: &str = "즐겨찾기";

/// Key generations of the reads the groups are built from.
const DRIVES: u32 = 1;
const NETWORK_PLACES: u32 = 2;
const WSL_DISTROS: u32 = 3;

pub fn command(app: &mut App, cmd: Command, target: Target, out: &mut Out) {
    let busy = Some((command::scope(app, cmd, target), cmd));
    let node = match target {
        Target::Node(id) => Some(id),
        _ => None,
    };
    match cmd {
        Command::ToggleTree => app.tree.visible = !app.tree.visible,
        // The icon of the panel that is showing folds it; any other press shows its panel.
        Command::ShowPanel(panel) => {
            let folds = app.tree.visible && app.side == panel;
            app.side = panel;
            app.tree.visible = !folds;
        }
        Command::CollapseTree => collapse_all(&mut app.tree),
        Command::PinCurrentFolder => {
            let shown = app.ws.active_pane().active_tab().nav.folder.clone();
            if let Some(folder) = shown {
                pin(app, folder, busy, out);
            }
        }
        Command::FavPin => {
            let at = node
                .and_then(|id| app.tree.node(id))
                .map(|n| n.location.clone());
            if let Some(at) = at {
                pin(app, at, busy, out);
            }
        }
        Command::FavRename => {
            if let Some(at) = node.and_then(|id| app.tree.favorite_index(id)) {
                app.tree.favorites[at].editing = true;
            }
        }
        Command::FavCancelRename => end_label_edit(&mut app.tree),
        Command::FavUp | Command::FavDown => {
            let Some(at) = node.and_then(|id| app.tree.favorite_index(id)) else {
                return;
            };
            let to = if cmd == Command::FavUp {
                at.checked_sub(1)
            } else {
                Some(at + 1).filter(|&to| to < app.tree.favorites.len())
            };
            if let Some(to) = to {
                app.tree.favorites.swap(at, to);
                favorites_changed(app, busy, out);
            }
        }
        Command::FavUnpin => {
            if let Some(at) = node.and_then(|id| app.tree.favorite_index(id)) {
                app.tree.favorites.remove(at);
                favorites_changed(app, busy, out);
            }
        }
        _ => {}
    }
}

impl Tree {
    fn tops(&self) -> impl Iterator<Item = &TreeNode> {
        let groups = self.groups.iter().flat_map(|g| &g.nodes);
        self.favorites.iter().map(|f| &f.node).chain(groups)
    }

    fn tops_mut(&mut self) -> impl Iterator<Item = &mut TreeNode> {
        let favorites = self.favorites.iter_mut().map(|f| &mut f.node);
        favorites.chain(self.groups.iter_mut().flat_map(|g| &mut g.nodes))
    }

    pub(crate) fn node(&self, id: NodeId) -> Option<&TreeNode> {
        self.tops().find_map(|n| n.find(id))
    }

    fn node_mut(&mut self, id: NodeId) -> Option<&mut TreeNode> {
        self.tops_mut().find_map(|n| n.find_mut(id))
    }

    pub(crate) fn favorite_index(&self, id: NodeId) -> Option<usize> {
        self.favorites.iter().position(|f| f.node.id == id)
    }

    /// Paths are compared as the file system does: `C:\work` is `C:\WORK`.
    fn has_favorite(&self, at: &Location) -> bool {
        let key = at.folder_key();
        self.favorites
            .iter()
            .any(|f| f.node.location.folder_key() == key)
    }
}

impl TreeNode {
    fn new(id: NodeId, label: String, location: Location, network: bool) -> TreeNode {
        TreeNode {
            id,
            label,
            network: network || location.is_network(),
            location,
            expanded: false,
            children: Children::Unread,
            reading: 0,
            expand_when_read: false,
        }
    }

    pub(crate) fn kids(&self) -> &[TreeNode] {
        match &self.children {
            Children::Read(kids) => kids,
            _ => &[],
        }
    }

    fn find(&self, id: NodeId) -> Option<&TreeNode> {
        if self.id == id {
            return Some(self);
        }
        self.kids().iter().find_map(|k| k.find(id))
    }

    fn find_mut(&mut self, id: NodeId) -> Option<&mut TreeNode> {
        if self.id == id {
            return Some(self);
        }
        match &mut self.children {
            Children::Read(kids) => kids.iter_mut().find_map(|k| k.find_mut(id)),
            _ => None,
        }
    }

    /// This node and every node read under it.
    fn visit_mut(&mut self, f: &mut impl FnMut(&mut TreeNode)) {
        f(self);
        if let Children::Read(kids) = &mut self.children {
            kids.iter_mut().for_each(|k| k.visit_mut(f));
        }
    }

    /// A node not read yet may have folders; one read and found without any cannot open.
    pub(crate) fn can_expand(&self) -> bool {
        !matches!(&self.children, Children::Read(kids) if kids.is_empty())
    }

    fn collapse(&mut self) {
        self.expanded = false;
        if let Children::Read(kids) = &mut self.children {
            kids.iter_mut().for_each(TreeNode::collapse);
        }
    }
}

fn fresh_id(next_id: &mut u64) -> NodeId {
    *next_id += 1;
    NodeId(*next_id - 1)
}

/// Asks for the node's child folders. The children it has stay on screen until the answer
/// replaces them.
fn read_children(node: &mut TreeNode, show_hidden: bool, next_op: &mut u32, out: &mut Out) {
    node.reading = *next_op;
    *next_op += 1;
    if matches!(node.children, Children::Unread) {
        node.children = Children::Reading;
    }
    let key = CancelKey {
        owner: Owner::Node(node.id),
        slot: Slot::TreeChildren,
        gen: node.reading,
    };
    let job = Job::TreeChildren {
        folder: node.location.clone(),
        show_hidden,
    };
    out.push(Effect::Io(IoRequest { key, job }));
}

// ---- roots (spec 04 §8.2) ----

/// Asks for everything the groups are made of. Asked again, their nodes are replaced, not
/// added to, and what was open under them is gone; whether a group is open stays.
pub(crate) fn load_roots(app: &mut App, out: &mut Out) {
    app.tree.loading = Some(RootsLoad::default());
    let reads = [
        (DRIVES, Job::Drives),
        (NETWORK_PLACES, Job::NetworkPlaces),
        (WSL_DISTROS, Job::WslDistros),
    ];
    for (gen, job) in reads {
        let key = CancelKey {
            owner: Owner::Workspace,
            slot: Slot::TreeChildren,
            gen,
        };
        out.push(Effect::Io(IoRequest { key, job }));
    }
}

/// One of the lists arrived; a list that could not be read is empty. With all in, the
/// groups fill: `내 PC` with the network places as named and then the drives in their order,
/// `네트워크` with the servers mapped drives point at (each once, in first-seen order,
/// labelled with its path), `Linux` with the WSL distributions.
pub fn on_roots(app: &mut App, key: CancelKey, body: Reply) {
    let Some(loading) = &mut app.tree.loading else {
        return;
    };
    let places = |body: Reply| match body {
        Reply::Places(found) => found,
        _ => Vec::new(),
    };
    match key.gen {
        DRIVES => {
            let drives = match body {
                Reply::Drives(drives) => drives,
                _ => Vec::new(),
            };
            loading.drives = Some(drives);
        }
        NETWORK_PLACES => loading.places = Some(places(body)),
        WSL_DISTROS => loading.distros = Some(places(body)),
        _ => return,
    }
    finish_roots(app);
}

fn finish_roots(app: &mut App) {
    let Some(loading) = &app.tree.loading else {
        return;
    };
    let (Some(drives), Some(places), Some(distros)) =
        (&loading.drives, &loading.places, &loading.distros)
    else {
        return;
    };
    let mut servers: Vec<&Location> = Vec::new();
    for server in drives.iter().filter_map(|d| d.server.as_ref()) {
        if !servers.contains(&server) {
            servers.push(server);
        }
    }
    let next_id = &mut app.next_id;
    let mut root = |label: String, at: &Location, network: bool| {
        TreeNode::new(fresh_id(next_id), label, at.clone(), network)
    };
    let mut this_pc: Vec<TreeNode> = Vec::new();
    for (label, at) in places {
        this_pc.push(root(label.clone(), at, false));
    }
    for Drive {
        root: at,
        label,
        server,
    } in drives
    {
        this_pc.push(root(label.clone(), at, server.is_some()));
    }
    let network = servers
        .into_iter()
        .map(|server| root(server.display().to_display(), server, true))
        .collect();
    let linux = distros
        .iter()
        .map(|(label, at)| root(label.clone(), at, false))
        .collect();
    let mut filled = [this_pc, network, linux].into_iter();
    for group in &mut app.tree.groups {
        group.nodes = filled.next().unwrap_or_default();
        group.expanded &= group.kind == GroupKind::ThisPc || !group.nodes.is_empty();
    }
    app.tree.loading = None;
}

// ---- lazy expansion (spec 04 §8.3) ----

/// The arrow of a row was toggled. Opening a node not read yet asks for its children, once;
/// folding asks nothing.
pub fn set_expanded(app: &mut App, id: NodeId, expanded: bool, out: &mut Out) {
    let tree = &mut app.tree;
    if id == tree.group {
        tree.favorites_expanded = expanded && !tree.favorites.is_empty();
        return;
    }
    if let Some(group) = tree.groups.iter_mut().find(|g| g.id == id) {
        group.expanded = expanded && !group.nodes.is_empty();
        return;
    }
    let show_hidden = tree.show_hidden;
    if let Some(node) = tree.node_mut(id) {
        node.expanded = expanded;
        if expanded && matches!(node.children, Children::Unread) {
            read_children(node, show_hidden, &mut app.next_op, out);
        }
    }
}

/// Folders only, in natural name order. A child of a network node is a network node.
fn child_nodes(
    parent: &TreeNode,
    found: Vec<(String, Location)>,
    next_id: &mut u64,
) -> Vec<TreeNode> {
    let mut named: Vec<(Name, String, Location)> = found
        .into_iter()
        .map(|(label, at)| (Name::new(WStr::from(label.as_str())), label, at))
        .collect();
    named.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    named
        .into_iter()
        .map(|(_, label, at)| TreeNode::new(fresh_id(next_id), label, at, parent.network))
        .collect()
}

/// A node's children arrived. A folder that cannot be read has none. When the node already
/// had children (a reread after the hidden policy changed), the new child of every folder
/// that was open before is read in its turn and then opened, so the place being looked at
/// is kept (spec 04 §8.7).
pub fn on_reply(app: &mut App, key: CancelKey, body: Reply, out: &mut Out) {
    let Owner::Node(id) = key.owner else {
        return;
    };
    let show_hidden = app.tree.show_hidden;
    let (next_id, next_op) = (&mut app.next_id, &mut app.next_op);
    let Some(node) = app.tree.node_mut(id).filter(|n| n.reading == key.gen) else {
        return;
    };
    let found = match body {
        Reply::Places(found) => found,
        _ => Vec::new(),
    };
    let mut kids = child_nodes(node, found, next_id);
    let before = match std::mem::replace(&mut node.children, Children::Reading) {
        Children::Read(before) => before,
        _ => Vec::new(),
    };
    for old in before {
        let reopen = if policy::hidden_reread_opens_every_read_node() {
            matches!(old.children, Children::Read(_))
        } else {
            old.expanded
        };
        let same = |k: &&mut TreeNode| k.location.folder_key() == old.location.folder_key();
        if let Some(kid) = kids.iter_mut().find(same).filter(|_| reopen) {
            kid.children = old.children;
            kid.expand_when_read = true;
            read_children(kid, show_hidden, next_op, out);
        }
    }
    node.children = Children::Read(kids);
    node.reading = 0;
    if std::mem::take(&mut node.expand_when_read) {
        node.expanded = true;
    }
}

/// Spec 04 §8.7: the tree does not reread on its own; the workspace calls this after the
/// policy changed. Only top-level nodes already read are read again; the rest read under
/// the new policy when they are first opened.
pub(crate) fn hidden_changed(app: &mut App, show: bool, out: &mut Out) {
    app.tree.show_hidden = show;
    let next_op = &mut app.next_op;
    for node in app.tree.tops_mut() {
        if matches!(node.children, Children::Read(_)) {
            read_children(node, show, next_op, out);
        }
    }
}

/// A pane's watch saw names come, go or change in `folder` (spec 04 §8.3, E-8). Every node of
/// that folder whose children were read reads them again; what was open under it stays open.
pub(crate) fn folder_changed(app: &mut App, folder: &Location, out: &mut Out) {
    let key = folder.folder_key();
    let show_hidden = app.tree.show_hidden;
    let next_op = &mut app.next_op;
    let mut reread = |node: &mut TreeNode| {
        if node.location.folder_key() == key && matches!(node.children, Children::Read(_)) {
            read_children(node, show_hidden, next_op, out);
        }
    };
    for top in app.tree.tops_mut() {
        top.visit_mut(&mut reread);
    }
}

// ---- selection, folding, width (spec 04 §8.4-§8.5) ----

/// A row was pressed. Only a node that becomes selected sends the active pane's active tab
/// to its folder; the tree never follows the pane back. The favorites group is no folder.
pub fn select(app: &mut App, id: NodeId, out: &mut Out) {
    let again = app.tree.selected == Some(id);
    app.tree.selected = Some(id);
    if again && !policy::reselecting_tree_node_navigates() {
        return;
    }
    let Some(to) = app.tree.node(id).map(|n| n.location.clone()) else {
        return;
    };
    let active = app.ws.active;
    if let Some(pane) = app.ws.panes.iter_mut().find(|p| p.id == active) {
        nav::navigate(pane.active_tab_mut(), to, out);
    }
}

/// Every node at every depth and every group fold. What was read stays read.
fn collapse_all(tree: &mut Tree) {
    tree.favorites_expanded = false;
    tree.groups.iter_mut().for_each(|g| g.expanded = false);
    tree.tops_mut().for_each(TreeNode::collapse);
}

/// Out-of-range widths snap to the nearest bound; NaN is the minimum.
pub fn set_width(tree: &mut Tree, width: f32) {
    tree.width = if (MIN_WIDTH..=MAX_WIDTH).contains(&width) {
        width
    } else if width > MAX_WIDTH {
        MAX_WIDTH
    } else {
        MIN_WIDTH
    };
}

// ---- favorites (spec 04 §8.6) ----

fn favorite(at: Location, label: String, next_id: &mut u64) -> Favorite {
    Favorite {
        node: TreeNode::new(fresh_id(next_id), label, at, false),
        editing: false,
    }
}

/// The favorites as the file holds them.
pub fn on_favorites(app: &mut App, read: StoreRead<Vec<(Location, String)>>) {
    let list = match read {
        StoreRead::Ok(list) => list,
        StoreRead::Corrupt | StoreRead::Unreadable => Vec::new(),
    };
    let next_id = &mut app.next_id;
    let favorites = list
        .into_iter()
        .map(|(at, label)| favorite(at, label, next_id));
    app.tree.favorites = favorites.collect();
    app.tree.favorites_expanded &= !app.tree.favorites.is_empty();
}

fn end_label_edit(tree: &mut Tree) {
    tree.favorites.iter_mut().for_each(|f| f.editing = false);
}

/// The list changed: its nodes are made anew (what was open under them is gone, the rest of
/// the tree is untouched), the group stays as it was unless it emptied, and the whole list
/// is saved at once. A failed save is not shown; the next change saves again.
fn favorites_changed(app: &mut App, busy: Option<(Scope, Command)>, out: &mut Out) {
    let next_id = &mut app.next_id;
    for f in &mut app.tree.favorites {
        f.node = TreeNode::new(
            fresh_id(next_id),
            std::mem::take(&mut f.node.label),
            f.node.location.clone(),
            false,
        );
        f.editing = false;
    }
    app.tree.favorites_expanded &= !app.tree.favorites.is_empty();
    let list = app.tree.favorites.iter();
    let list = list.map(|f| (f.node.location.clone(), f.node.label.clone()));
    let job = Job::SaveFavorites(list.collect());
    io::ask(
        app,
        Owner::Workspace,
        Slot::Store,
        busy,
        FollowUp::Silent,
        job,
        out,
    );
}

/// One folder to the end of the list, labelled with its name; nothing when it is there.
fn pin(app: &mut App, at: Location, busy: Option<(Scope, Command)>, out: &mut Out) {
    if app.tree.has_favorite(&at) {
        return;
    }
    let label = at.name().to_display();
    let added = favorite(at, label, &mut app.next_id);
    app.tree.favorites.push(added);
    favorites_changed(app, busy, out);
}

/// Enter in a favorite's label editor: the editor closes first; a blank label keeps the old
/// one, anything else is trimmed and saved. The path stays.
pub fn commit_label(app: &mut App, node: NodeId, text: &str, out: &mut Out) {
    let Some(at) = app.tree.favorite_index(node) else {
        return;
    };
    let f = &mut app.tree.favorites[at];
    if !std::mem::take(&mut f.editing) {
        return;
    }
    let label = text.trim();
    if !label.is_empty() {
        f.node.label = label.to_string();
        favorites_changed(app, None, out);
    }
}

/// Paths dropped on the tree or pinned from a shell menu's own row, as display paths. One
/// that does not parse, is already a favorite or repeats in the batch is skipped; a root is
/// a folder without asking; for the rest the file system is asked off the UI thread, and
/// only real folders are kept (spec 04 §8.6, 05 즐겨찾기로 끌어 놓기).
pub fn add_favorites(
    app: &mut App,
    paths: Vec<Vec<u16>>,
    busy: Option<(Scope, Command)>,
    _env: &Env,
    out: &mut Out,
) {
    let mut candidates: Vec<Location> = Vec::new();
    for at in paths.iter().filter_map(|p| Location::parse(p).ok()) {
        let key = at.folder_key();
        let repeated = candidates.iter().any(|c| c.folder_key() == key);
        if !repeated && !app.tree.has_favorite(&at) {
            candidates.push(at);
        }
    }
    let unknown: Vec<Vec<u16>> = candidates
        .iter()
        .filter(|c| c.parent().is_some())
        .map(|c| c.display().units().to_vec())
        .collect();
    if unknown.is_empty() {
        return on_folders(app, candidates, Reply::Bools(Vec::new()), busy, out);
    }
    let then = FollowUp::Favorites(candidates);
    let job = Job::IsFolder(unknown);
    io::ask(app, Owner::Workspace, Slot::Store, busy, then, job, out);
}

/// Which of the asked paths are folders is known. The kept ones go to the end of the list
/// in the order they came, and the list is saved once, if it grew at all.
pub fn on_folders(
    app: &mut App,
    candidates: Vec<Location>,
    body: Reply,
    busy: Option<(Scope, Command)>,
    out: &mut Out,
) {
    let mut answers = match body {
        Reply::Bools(answers) => answers.into_iter(),
        _ => Vec::new().into_iter(),
    };
    let mut grew = false;
    for at in candidates {
        let folder = at.parent().is_none() || answers.next().unwrap_or(false);
        if folder && !app.tree.has_favorite(&at) {
            let label = at.name().to_display();
            let added = favorite(at, label, &mut app.next_id);
            app.tree.favorites.push(added);
            grew = true;
        }
    }
    if grew {
        favorites_changed(app, busy, out);
    }
}

/// The side panel the activity bar shows.
pub fn panel(app: &App) -> Option<SidePanel> {
    app.tree.visible.then_some(app.side)
}
