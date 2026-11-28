// Sends each tray callback message to a NotifyIcon that is never visible and prints which
// ones raise DoubleClick. Right button up is left out: it would open the context menu.
//
//   dotnet run   (from tools/tray-probe; prints one "message raised" line per message)
using System.Reflection;
using System.Runtime.InteropServices;

internal static class Program
{
    [DllImport("user32.dll")]
    private static extern IntPtr SendMessageW(IntPtr hwnd, int msg, IntPtr wparam, IntPtr lparam);

    [STAThread]
    private static void Main()
    {
        using var icon = new NotifyIcon { Text = "probe", Visible = false };
        var raised = false;
        icon.DoubleClick += (_, _) => raised = true;

        var window = (NativeWindow)typeof(NotifyIcon)
            .GetField("_window", BindingFlags.Instance | BindingFlags.NonPublic)!
            .GetValue(icon)!;
        var callback = (int)typeof(NotifyIcon)
            .GetField("WM_TRAYMOUSEMESSAGE", BindingFlags.Static | BindingFlags.NonPublic)!
            .GetValue(null)!;
        // An invisible icon has not made its window yet; Visible = true would also add it.
        if (window.Handle == IntPtr.Zero)
        {
            window.CreateHandle(new CreateParams());
        }
        Console.WriteLine($"callback=0x{callback:X} hwnd={window.Handle}");

        var messages = new (string Name, int Value)[]
        {
            ("WM_LBUTTONDOWN", 0x0201), ("WM_LBUTTONUP", 0x0202), ("WM_LBUTTONDBLCLK", 0x0203),
            ("WM_RBUTTONDOWN", 0x0204), ("WM_RBUTTONDBLCLK", 0x0206),
            ("WM_MBUTTONDOWN", 0x0207), ("WM_MBUTTONUP", 0x0208), ("WM_MBUTTONDBLCLK", 0x0209),
        };
        foreach (var (name, value) in messages)
        {
            raised = false;
            SendMessageW(window.Handle, callback, IntPtr.Zero, value);
            Console.WriteLine($"{name} {raised}");
        }
    }
}
