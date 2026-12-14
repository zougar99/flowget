using System.ComponentModel;
using System.Runtime.CompilerServices;

namespace FlowGet.WinUI.Models;

public sealed class DownloadItem : INotifyPropertyChanged
{
    private DownloadDto _data;

    public DownloadItem(DownloadDto data) => _data = data;

    public string Id => _data.Id;
    public string Name => _data.Name;
    public string Url => _data.Url;
    public string SaveDir => _data.SaveDir;
    public ulong Size => _data.Size;
    public ulong Downloaded => _data.Downloaded;
    public ulong Speed => _data.Speed;
    public string Status => _data.Status;
    public string Source => _data.Source;
    public string Category => _data.Category;
    public uint Connections => _data.Connections;
    public string? Error => _data.Error;
    public IReadOnlyList<ulong> Samples => _data.Samples;
    public double Progress => Size == 0 ? 0 : Math.Clamp(Downloaded * 100d / Size, 0, 100);
    public string PercentText => $"{Progress:0.0}%";
    public string SizeText => Size == 0 ? $"{FormatBytes(Downloaded)} downloaded" : $"{FormatBytes(Downloaded)} of {FormatBytes(Size)}";
    public string SpeedText => FormatSpeed(Speed);
    public string EtaText => IsActive && Speed > 0 && Size > Downloaded ? FormatDuration((Size - Downloaded) / Speed) : "—";
    public bool IsActive => Status is "starting" or "downloading" or "verifying";
    public bool CanStart => Status is "queued" or "paused" or "failed";
    public bool NeedsApproval => Status == "pendingApproval";
    public string StatusLabel => Status switch
    {
        "pendingApproval" => "Needs approval",
        "starting" => "Starting",
        "downloading" => "Downloading",
        "verifying" => "Verifying",
        "completed" => "Completed",
        "failed" => "Failed",
        "paused" => "Paused",
        "cancelled" => "Cancelled",
        _ => "Queued",
    };
    public string SourceLabel => Source switch
    {
        "manual" => "Added manually",
        "chrome" => "Chrome",
        "firefox" => "Firefox",
        "watchFolder" => "Watch folder",
        "scheduler" => "Scheduler",
        _ => Source,
    };

    public event PropertyChangedEventHandler? PropertyChanged;

    public void Update(DownloadDto next)
    {
        var old = _data;
        _data = next;
        if (old.Status != next.Status || old.Downloaded != next.Downloaded || old.Size != next.Size ||
            old.Speed != next.Speed || old.Error != next.Error || old.Connections != next.Connections ||
            old.SaveDir != next.SaveDir || old.Samples.Count != next.Samples.Count)
        {
            OnPropertyChanged(string.Empty);
        }
    }

    private void OnPropertyChanged([CallerMemberName] string? propertyName = null) =>
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));

    public static string FormatBytes(ulong bytes)
    {
        string[] units = ["B", "KB", "MB", "GB", "TB"];
        double value = bytes;
        var unit = 0;
        while (value >= 1024 && unit < units.Length - 1)
        {
            value /= 1024;
            unit++;
        }
        return unit == 0 ? $"{value:0} {units[unit]}" : $"{value:0.##} {units[unit]}";
    }

    private static string FormatSpeed(ulong bytesPerSecond) => $"{FormatBytes(bytesPerSecond)}/s";

    private static string FormatDuration(ulong seconds)
    {
        var duration = TimeSpan.FromSeconds(Math.Min(seconds, (ulong)TimeSpan.MaxValue.TotalSeconds));
        if (duration.TotalDays >= 1) return $"{(int)duration.TotalDays}d {duration.Hours}h";
        if (duration.TotalHours >= 1) return $"{(int)duration.TotalHours}h {duration.Minutes}m";
        if (duration.TotalMinutes >= 1) return $"{duration.Minutes}m {duration.Seconds}s";
        return $"{duration.Seconds}s";
    }
}
