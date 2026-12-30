using LibreHardwareMonitor.Hardware;
using System.Diagnostics;
using System.Text.RegularExpressions;
using System.Security.Principal;

namespace Island.Sensors;

internal sealed class HardwareSampler : IDisposable
{
    private readonly Computer computer = new()
    {
        IsCpuEnabled = true, IsGpuEnabled = true,
        IsBatteryEnabled = false, IsControllerEnabled = false,
        IsPowerMonitorEnabled = false, IsMemoryEnabled = false,
        IsMotherboardEnabled = false, IsNetworkEnabled = false,
        IsPsuEnabled = false, IsStorageEnabled = false
    };
    private bool opened;

    private static string PawnStatus(List<string> errors)
    {
        try
        {
            using var query = Process.Start(new ProcessStartInfo(
                Path.Combine(Environment.SystemDirectory, "sc.exe"), "query PawnIO")
            {
                UseShellExecute = false,
                RedirectStandardOutput = true,
                CreateNoWindow = true
            })!;
            string output = query.StandardOutput.ReadToEnd();
            query.WaitForExit();
            if (query.ExitCode == 1060) return "missing";
            // Parse the service state, independent of the localized field label.
            var match = Regex.Match(output, @"(?m)^\s*[^:\r\n]+:\s*[1-7]\s+(STOPPED|START_PENDING|STOP_PENDING|RUNNING|CONTINUE_PENDING|PAUSE_PENDING|PAUSED)\b");
            if (query.ExitCode == 0 && match.Success)
                return match.Groups[1].Value.ToLowerInvariant();
            errors.Add($"PawnIO: sc query exited {query.ExitCode}: {output.Trim()}");
        }
        catch (Exception ex) { errors.Add($"PawnIO: {ex.Message}"); }
        return "unknown";
    }

    public object Sample(bool compact = false)
    {
        using var identity = WindowsIdentity.GetCurrent();
        bool admin = new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator);
        List<string> errors = [];
        List<Reading> sensors = [];
        List<object> hardware = [];
        var pawn = PawnStatus(errors);

        void Visit(IHardware device)
        {
            var type = device.HardwareType.ToString();
            hardware.Add(new { hardware_type = type, hardware_name = device.Name });
            try
            {
                device.Update();
                foreach (var sensor in device.Sensors)
                {
                    if (sensor.SensorType is not (SensorType.Temperature or SensorType.Load)) continue;
                    var value = sensor.Value;
                    sensors.Add(new(type, device.Name, sensor.Identifier.ToString(), sensor.Name,
                        value is float t && float.IsFinite(t) ? t : null));
                }
            }
            catch (Exception ex) { errors.Add($"{device.Name}: {ex.Message}"); }
            foreach (var child in device.SubHardware) Visit(child);
        }

        try
        {
            if (!opened)
            {
                computer.Open();
                opened = true;
            }
            foreach (var device in computer.Hardware) Visit(device);
        }
        catch (Exception ex)
        {
            errors.Add($"LHM: {ex.GetBaseException().Message}");
            if (!opened) computer.Close();
        }

        var (cpu, gpu) = SensorSelector.Select(sensors);
        var gpuPct = SensorSelector.SelectGpuLoad(sensors);
        if (compact)
            return new
            {
                version = 1, cpu_temp_c = cpu, gpu_temp_c = gpu, gpu_pct = gpuPct,
                sampled_at = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(),
                status = cpu != null && gpu != null ? "ok" : cpu == null && gpu == null ? "unavailable" : "partial",
                is_admin = admin, pawnio_status = pawn
            };
        return new
        {
            version = 1, cpu_temp_c = cpu, gpu_temp_c = gpu, gpu_pct = gpuPct, sampled_at = DateTimeOffset.UtcNow,
            status = (cpu, gpu) switch
            {
                (null, null) => "unavailable",
                (null, _) or (_, null) => "partial",
                _ => "ok"
            },
            is_admin = admin, pawnio_status = pawn, errors, hardware, sensors
        };
    }

    public void Dispose() => computer.Close();
}


