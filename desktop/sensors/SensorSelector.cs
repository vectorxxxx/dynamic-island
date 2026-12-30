namespace Island.Sensors;

internal record Reading(string HardwareType, string HardwareName, string Id, string Name, float? Value);

internal static class SensorSelector
{
    // Match system_tools.rs: ties keep the first valid reading.
    public static (int? Cpu, int? Gpu) Select(IEnumerable<Reading> sensors)
    {
        (int Rank, int? Value) cpu = default, gpu = default;
        foreach (var sensor in sensors)
        {
            if (sensor.Value is not (> 0 and <= 130)) continue;
            var id = sensor.Id.ToLowerInvariant();
            if (!id.Contains("/temperature/")) continue;
            bool isCpu = id.Contains("cpu");
            if (!isCpu && !id.Contains("gpu")) continue;

            var name = sensor.Name.Trim().ToLowerInvariant();
            bool named = isCpu
                ? name is "core (tctl/tdie)" or "cpu package" or "package" or "tctl/tdie" or "cpu"
                : name is "gpu core" or "gpu temperature" or "core";
            var exact = isCpu ? "/amdcpu/0/temperature/2" : "/gpu-nvidia/0/temperature/0";
            int rank = id == exact ? 3 : named ? 2 : 1;
            ref var best = ref (isCpu ? ref cpu : ref gpu);
            if (rank > best.Rank)
                best = (rank, (int)MathF.Round(sensor.Value.Value, MidpointRounding.AwayFromZero));
        }
        return (cpu.Value, gpu.Value);
    }

    public static int? SelectGpuLoad(IEnumerable<Reading> sensors)
    {
        (int Rank, int? Value) best = default;
        foreach (var sensor in sensors)
        {
            if (sensor.Value is not (>= 0 and <= 100)) continue;
            var id = sensor.Id.ToLowerInvariant();
            if (!id.Contains("gpu") || !id.Contains("/load/")) continue;
            var name = sensor.Name.Trim().ToLowerInvariant();
            bool named = name is "gpu core" or "d3d 3d" or "core" or "gpu";
            int rank = id == "/gpu-nvidia/0/load/0" ? 3 : named ? 2 : 1;
            if (rank > best.Rank)
                best = (rank, (int)MathF.Round(sensor.Value.Value, MidpointRounding.AwayFromZero));
        }
        return best.Value;
    }

    public static void SelfTest()
    {
        var load = new Reading("", "", "/gpu/0/load/1", "Other", 41.5f);
        var core = load with { Id = "/GPU-NVIDIA/0/load/0", Value = 0 };
        void CheckLoad(int? expected, params Reading[] inputs)
        {
            var actual = SelectGpuLoad(inputs);
            if (actual != expected) throw new Exception($"GPU load: expected {expected}, got {actual}");
        }
        CheckLoad(null, load with { Id = "/cpu/load/0" }, load with { Id = "/gpu/temperature/0" });
        foreach (float? bad in new float?[] { null, float.NaN, -1, 100.01f, float.PositiveInfinity })
        {
            CheckLoad(null, core with { Value = bad });
            CheckLoad(42, core with { Value = bad }, load);
        }
        foreach (var name in new[] { "GPU Core", "D3D 3D", "Core", "GPU" })
        {
            var named = load with { Name = name, Value = 100 };
            CheckLoad(100, load, named, named with { Value = 70 });
            CheckLoad(0, named, core, load);
        }

        if (Select([]) != (null, null)) throw new Exception("Empty list");
        foreach (bool cpu in new[] { true, false })
        {
            string id = cpu ? "/amdcpu/0/temperature/2" : "/gpu-nvidia/0/temperature/0";
            var fallback = new Reading("", "", id[..^1] + "9", "Other", 41.5f);
            var exact = fallback with { Id = id.ToUpperInvariant(), Value = 130 };
            void Check(int? expected, params Reading[] inputs)
            {
                var result = Select(inputs);
                if (result != (cpu ? (expected, (int?)null) : ((int?)null, expected)))
                    throw new Exception($"{id}: expected {expected}, got {result}");
            }
            Check(42, fallback);
            Check(null, fallback with { Id = "/cpu/0/load/1" });
            foreach (float? bad in new float?[] { null, float.NaN, 0, -1, 130.01f, float.PositiveInfinity })
            {
                Check(null, exact with { Value = bad });
                Check(42, exact with { Value = bad }, fallback);
            }
            foreach (var name in cpu
                ? new[] { "Core (Tctl/Tdie)", "CPU Package", "Package", "Tctl/Tdie", "CPU" }
                : new[] { "GPU Core", "GPU Temperature", "Core" })
            {
                var named = fallback with { Name = $" {name} ", Value = 60 };
                Check(60, fallback, named, named with { Value = 70 });
                Check(130, named, exact, fallback);
                Check(130, exact, named);
            }
        }
    }
}
