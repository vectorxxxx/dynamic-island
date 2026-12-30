using System.Text.Json;
using Island.Sensors;

if (args is ["--self-test"])
{
    SensorSelector.SelfTest();
    Console.WriteLine("SensorSelector: PASS");
    return 0;
}

int interval = 2000;
bool once = args is ["--once"];
bool pipe = args is ["--pipe", ..];
if (!pipe && !once && args is not ["--watch"] &&
    !(args is ["--watch", "--interval-ms", var ms] && int.TryParse(ms, out interval) && interval > 0))
{
    Console.Error.WriteLine("Usage: island-sensors --once | --watch [--interval-ms N] | --pipe [--idle-seconds N] [--interval-ms N] [--pipe-name NAME] [--allow-sid SID] | --self-test");
    return 2;
}

using var stop = new CancellationTokenSource();
Console.CancelKeyPress += (_, e) =>
{
    e.Cancel = true;
    stop.Cancel();
};
if (pipe)
{
    try { return await PipeServer.Run(args[1..], stop.Token); }
    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
    {
        Console.Error.WriteLine(ex.Message);
        return 1;
    }
}
var options = new JsonSerializerOptions { PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower };
using var sampler = new HardwareSampler();
using var timer = new PeriodicTimer(TimeSpan.FromMilliseconds(interval));
try
{
    do
    {
        Console.WriteLine(JsonSerializer.Serialize(sampler.Sample(), options));
    } while (!once && await timer.WaitForNextTickAsync(stop.Token));
}
catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
return 0;

