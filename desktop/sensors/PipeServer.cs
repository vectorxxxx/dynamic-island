using System.IO.Pipes;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text.Json;

namespace Island.Sensors;

internal static class PipeServer
{
    public static async Task<int> Run(string[] args, CancellationToken stop)
    {
        int idle = 30, interval = 2000;
        using var identity = WindowsIdentity.GetCurrent();
        var user = identity.User!;
        string? name = null;
        if (args.Length % 2 != 0) return 2;
        for (int i = 0; i < args.Length; i += 2)
        {
            var value = args[i + 1];
            switch (args[i])
            {
                case "--idle-seconds" when int.TryParse(value, out idle) && idle is > 0 and <= 86400: break;
                case "--interval-ms" when int.TryParse(value, out interval) && interval > 0: break;
                case "--pipe-name": name = value; break;
                case "--allow-sid": user = new SecurityIdentifier(value); break;
                default: return 2;
            }
        }
        name ??= $"DynamicIsland.Sensors.v1.{user.Value}";
        var acl = new PipeSecurity();
        acl.SetAccessRuleProtection(true, false);
        acl.AddAccessRule(new(new SecurityIdentifier("S-1-5-2"), PipeAccessRights.FullControl, AccessControlType.Deny));
        foreach (var sid in new[] { "S-1-5-18", "S-1-5-32-544" })
            acl.AddAccessRule(new(new SecurityIdentifier(sid), PipeAccessRights.FullControl, AccessControlType.Allow));
        acl.AddAccessRule(new(user, PipeAccessRights.Read | PipeAccessRights.Synchronize, AccessControlType.Allow));

        // Keep the same first instance across disconnects so the name remains reserved.
        using var pipe = NamedPipeServerStreamAcl.Create(name, PipeDirection.Out, 1,
            PipeTransmissionMode.Byte, PipeOptions.Asynchronous | PipeOptions.FirstPipeInstance,
            0, 4096, acl);
        using var sampler = new HardwareSampler();
        while (!stop.IsCancellationRequested)
        {
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(stop);
            timeout.CancelAfter(TimeSpan.FromSeconds(idle));
            try { await pipe.WaitForConnectionAsync(timeout.Token); }
            catch (OperationCanceledException) { break; }
            try
            {
                while (pipe.IsConnected)
                {
                    byte[] line = JsonSerializer.SerializeToUtf8Bytes(sampler.Sample(true));
                    using var write = CancellationTokenSource.CreateLinkedTokenSource(stop);
                    write.CancelAfter(6000);
                    await pipe.WriteAsync(line, write.Token);
                    await pipe.WriteAsync("\n"u8.ToArray(), write.Token);
                    await Task.Delay(interval, stop);
                }
            }
            catch (IOException) { }
            catch (OperationCanceledException) { }
            pipe.Disconnect();
        }
        return 0;
    }
}
