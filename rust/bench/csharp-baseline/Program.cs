// Measures the C# app's own capture, OCR, Auto-Read and speech code, so the Rust version can be compared on equal terms.
using System.Diagnostics;
using System.Text.Json;
using GameTextReader.Core;
using GameTextReader.Windows;

var data = Path.GetFullPath(args[1]); var output = args[2]; var json = new JsonSerializerOptions { WriteIndented = true };
void Save(object value) { File.WriteAllText(output, JsonSerializer.Serialize(value, json)); Console.WriteLine("saved " + output); }
static double Cpu() => Process.GetCurrentProcess().TotalProcessorTime.TotalMilliseconds;
static double[] Sorted(IEnumerable<double> v) => v.Order().ToArray();
static object Stats(IEnumerable<double> values) { var v = Sorted(values); return new { median = Math.Round(v[v.Length / 2], 2), p95 = Math.Round(v[(int)((v.Length - 1) * .95)], 2), max = Math.Round(v[^1], 2), n = v.Length }; }
switch (args[0])
{
    case "ocr":
    {
        var corrector = new OcrCorrector(); corrector.Preload(); var ocr = new OcrService(); var results = new List<object>();
        using var doc = JsonDocument.Parse(File.ReadAllText(Path.Combine(data, "ocr", "manifest.json")));
        var items = doc.RootElement.EnumerateArray().Select(e => (file: e.GetProperty("file").GetString()!, category: e.GetProperty("category").GetString()!)).ToArray();
        using (var warm = new Bitmap(Path.Combine(data, "ocr", items[0].file))) await ocr.RecognizeAsync(warm, "standard", default);
        foreach (var mode in new[] { "standard", "enhanced" }) foreach (var item in items)
        {
            using var image = new Bitmap(Path.Combine(data, "ocr", item.file)); var cpu = Cpu(); var r = await ocr.RecognizeAsync(image, mode, default); cpu = Cpu() - cpu;
            var fixedText = corrector.Correct(r.Text, new() { Strength = "conservative" });
            results.Add(new { mode, item.file, item.category, raw = r.Text, corrected = fixedText.CorrectedText, ms = r.ElapsedMs, correctionMs = fixedText.ElapsedMs, passes = r.Attempts, cpuMs = cpu });
        }
        Save(results); break;
    }
    case "pipeline":
    {
        var corrector = new OcrCorrector(); var load = Stopwatch.StartNew(); corrector.Preload(); var loadMs = load.Elapsed.TotalMilliseconds; var service = new CaptureService(corrector); var rows = new List<object>(); var primary = NativeDesktop.Monitors().First(m => m.Primary);
        foreach (var (w, h) in new[] { (917, 155), (1366, 248), (1900, 1000) })
        {
            int[] region = [primary.Left + 10, primary.Top + 10, primary.Left + 10 + w, primary.Top + 10 + h]; var grabs = new List<double>(); var prints = new List<double>();
            for (int i = 0; i < 40; i++) { var t = Stopwatch.GetTimestamp(); using var b = NativeDesktop.Capture(region); grabs.Add(Stopwatch.GetElapsedTime(t).TotalMilliseconds); t = Stopwatch.GetTimestamp(); OcrService.Fingerprint(b); prints.Add(Stopwatch.GetElapsedTime(t).TotalMilliseconds); }
            rows.Add(new { size = $"{w}x{h}", captureMs = Stats(grabs), fingerprintMs = Stats(prints) });
        }
        Save(new { dictionaryLoadMs = loadMs, rows }); break;
    }
    case "auto":
    {
        var runs = new List<object>(); var folders = Directory.GetDirectories(Path.Combine(data, "auto")).Order().ToArray(); var corrector = new OcrCorrector(); corrector.Preload();
        foreach (var speed in new[] { "normal", "fast", "instant" })
        {
            var cpu = Cpu(); var clock = Stopwatch.StartNew();
            var tasks = folders.Select(async folder =>
            {
                using var doc = JsonDocument.Parse(File.ReadAllText(Path.Combine(folder, "timeline.json"))); var end = doc.RootElement.GetProperty("end").GetInt32();
                var frames = doc.RootElement.GetProperty("frames").EnumerateArray().Select(f => (t: f.GetProperty("t").GetInt32(), image: new Bitmap(Path.Combine(folder, f.GetProperty("file").GetString()!)))).ToArray();
                var settings = SettingsCodec.Normalize(new()); settings.AutoRead.Speed = speed; settings.Ocr.RecognitionMode = "enhanced"; var lines = new List<object>(); var gate = new object(); int grabs = 0; var start = Stopwatch.StartNew();
                var env = new AutoReadEnvironment { Monitors = () => [new("TEST", 0, 0, 2000, 1000)], Foreground = _ => (42, 77u), Exists = _ => true, Bounds = _ => [0, 0, 2000, 1000], Grab = _ => { grabs++; var now = start.ElapsedMilliseconds; lock (frames) return new Bitmap(frames.Last(f => f.t <= now).image); } };
                using var watcher = new AutoReadWatcher(new CaptureService(corrector), () => settings.Clone(), env);
                watcher.Line += (_, _, r) => { lock (gate) lines.Add(new { t = start.ElapsedMilliseconds, text = r.Correction.CorrectedText }); }; watcher.CancelGrowth += (_, _) => { lock (gate) lines.Add(new { t = start.ElapsedMilliseconds, text = "<cancel>" }); };
                watcher.Start(new CaptureArea { Box = [0, 0, 917, 155] }); await Task.Delay(end); watcher.Stop(); return new { scenario = Path.GetFileName(folder), speed, spoken = lines, grabs };
            }).ToArray();
            var done = await Task.WhenAll(tasks); runs.Add(new { speed, cpuPercentPerWatcher = Math.Round((Cpu() - cpu) / clock.Elapsed.TotalMilliseconds * 100 / folders.Length, 2), scenarios = done });
        }
        Save(runs); break;
    }
    case "speech":
    {
        var rows = new List<object>(); var voices = (await SpeechService.ListVoicesAsync()).Where(v => v.Name.Contains("Ava") || v.Name.Contains("Aria") || v.Backend == "winrt" && v.Name.Contains("Zira") || v.Name.Contains("David Desktop")).ToArray();
        string[] texts = ["You always were a terrible liar, Orin.", "They call it Wyrmblood fever. No one has ever recovered from it. If Valdris falls, the whole valley burns. Is that what you want?"];
        foreach (var voice in voices)
        {
            using var speech = new SpeechService(); var started = new System.Collections.Concurrent.ConcurrentDictionary<long, TaskCompletionSource<long>>(); speech.Started += (id, _) => started.GetOrAdd(id, _ => new(TaskCreationOptions.RunContinuationsAsynchronously)).TrySetResult(Stopwatch.GetTimestamp());
            async Task<double> First(string text) { var t = Stopwatch.GetTimestamp(); var id = speech.Submit(SpeechText.Prepare(text), new(voice.Id, 0, 0)); var at = await started.GetOrAdd(id, _ => new(TaskCreationOptions.RunContinuationsAsynchronously)).Task.WaitAsync(TimeSpan.FromSeconds(30)); speech.StopAll(); await Task.Delay(120); return Stopwatch.GetElapsedTime(t, at).TotalMilliseconds; }
            var cold = await First("Ready."); var shortMs = new List<double>(); var longMs = new List<double>();
            for (int i = 0; i < 6; i++) { shortMs.Add(await First(texts[0] + new string('!', i % 2))); longMs.Add(await First(texts[1])); }
            rows.Add(new { voice = voice.Name, coldMs = Math.Round(cold), shortLine = Stats(shortMs), longLine = Stats(longMs) });
        }
        Save(rows); break;
    }
    case "core":
    {
        var source = File.ReadAllText(args[3]); var prepare = new List<double>(); var render = new List<double>();
        for (int i = 0; i < 25; i++) { var t = Stopwatch.GetTimestamp(); var d = SpeechText.Prepare(source, true); prepare.Add(Stopwatch.GetElapsedTime(t).TotalMilliseconds); t = Stopwatch.GetTimestamp(); MarkdownService.Render(source, d); render.Add(Stopwatch.GetElapsedTime(t).TotalMilliseconds); }
        Save(new { firstPrepareMs = prepare[0], firstRenderMs = render[0], prepareMs = Stats(prepare.Skip(3)), renderMs = Stats(render.Skip(3)) }); break;
    }
}
