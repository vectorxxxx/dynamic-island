using System;

static class SpectrumTests
{
    static void Main()
    {
        var samples = new float[1024];
        var silence = IslandSpectrum.Bars(samples, 0);
        if (Array.Exists(silence, value => value != 0)) throw new Exception("Silence must be flat");
        // FFT bin centers in the bass, low mid, upper mid and treble bands.
        int[] bins = { 2, 9, 37, 160 };
        for (int band = 0; band < bins.Length; ++band)
        {
            for (int i = 0; i < samples.Length; ++i)
                samples[i] = (float)(0.2 * Math.Sin(2 * Math.PI * bins[band] * i / samples.Length));
            var bars = IslandSpectrum.Bars(samples, 123);
            Console.WriteLine("Band {0}: {1}", band, string.Join(",", bars));
            if (bars[band] < 220 || bars[band] != Math.Max(Math.Max(bars[0], bars[1]), Math.Max(bars[2], bars[3])))
                throw new Exception("Incorrect dominant band");
            for (int i = 0; i < samples.Length; ++i) samples[i] *= 0.1f;
            if (IslandSpectrum.Bars(samples, 123)[band] >= bars[band])
                throw new Exception("A quieter tone must produce a lower level");
        }
    }
}
