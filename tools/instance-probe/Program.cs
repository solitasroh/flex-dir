// Drives the C# app's own SingleInstanceGate so the Rust instance module can be checked
// against it, byte for byte and over a real pipe.
//
//   InstanceProbe bytes <name> [args...]   hex of what the C# client writes for args
//   InstanceProbe serve <name> <count>     prints "ready", then one JSON array per activation
//   InstanceProbe send <name> [args...]    exit 0 delivered, 1 no listener (Program.cs rule)
//
// From tools/instance-probe: `dotnet build`. The Rust side runs it from an ignored test:
//   $env:FLEXDIR_INSTANCE_PROBE = "<repo>/tools/instance-probe/bin/Debug/net10.0/InstanceProbe.exe"
//   cargo test -p flexdir-win --test s06_03_instance -- --ignored
using System.IO.Pipes;
using System.Text.Json;

using FlexDir.Host.SingleInstance;

Console.OutputEncoding = new System.Text.UTF8Encoding(false);

switch (args[0])
{
    case "bytes":
    {
        var name = args[1];
        using var primary = SingleInstanceGate.Acquire(name);
        using var secondary = SingleInstanceGate.Acquire(name);
        await using var raw = new NamedPipeServerStream(
            name, PipeDirection.In, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);
        using var buffer = new MemoryStream();
        // Read while the client writes: the pipe has no buffer, so a write waits for a reader.
        var reading = Task.Run(async () =>
        {
            await raw.WaitForConnectionAsync();
            await raw.CopyToAsync(buffer);
        });
        var sent = await secondary.SendAsync(args[2..], TimeSpan.FromSeconds(3), CancellationToken.None);
        await reading;
        Console.WriteLine($"sent={sent} primary={primary.IsPrimary} secondary={secondary.IsPrimary}");
        Console.WriteLine(Convert.ToHexString(buffer.ToArray()));
        return 0;
    }
    case "serve":
    {
        using var gate = SingleInstanceGate.Acquire(args[1]);
        if (!gate.IsPrimary)
        {
            Console.WriteLine("not-primary");
            return 2;
        }
        var left = int.Parse(args[2]);
        Console.WriteLine("ready");
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
        await foreach (var activation in gate.ActivationsAsync(cts.Token))
        {
            Console.WriteLine(JsonSerializer.Serialize(activation));
            if (--left == 0)
            {
                break;
            }
        }
        return 0;
    }
    case "send":
    {
        using var gate = SingleInstanceGate.Acquire(args[1]);
        if (gate.IsPrimary)
        {
            Console.WriteLine("primary");
            return 2;
        }
        return await gate.SendAsync(args[2..], SingleInstanceGate.DefaultConnectTimeout, CancellationToken.None)
            ? 0
            : 1;
    }
    default:
        Console.WriteLine($"unknown mode {args[0]}");
        return 2;
}
