using System.Text.Json.Serialization;

namespace FlowGet.WinUI.Models;

public sealed class BootstrapDto
{
    public List<DownloadDto> Downloads { get; set; } = [];
    public List<CategoryDto> Categories { get; set; } = [];
    public SettingsDto Settings { get; set; } = new();
    public StatsDto Stats { get; set; } = new();
    public string Version { get; set; } = "";
    public EngineDto Engine { get; set; } = new();
}

public sealed class DownloadDto
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Url { get; set; } = "";
    public string SaveDir { get; set; } = "";
    public ulong Size { get; set; }
    public ulong Downloaded { get; set; }
    public ulong Speed { get; set; }
    public string Status { get; set; } = "queued";
    public string Source { get; set; } = "manual";
    public string Category { get; set; } = "other";
    public string? Queue { get; set; }
    public uint Connections { get; set; }
    public long AddedAt { get; set; }
    public long? FinishedAt { get; set; }
    public string? Error { get; set; }
    public List<ulong> Samples { get; set; } = [];
}

public sealed class CategoryDto
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string SaveDir { get; set; } = "";
    public uint Count { get; set; }
}

public sealed class SettingsDto
{
    public string Theme { get; set; } = "dark";
    public string Accent { get; set; } = "violet";
    public string Density { get; set; } = "comfortable";
    public uint MaxConnections { get; set; } = 8;
    public ulong GlobalSpeedLimit { get; set; }
    public string Locale { get; set; } = "en";
    public bool AutoStart { get; set; } = true;
    public bool CaptureLinks { get; set; } = true;
    public bool CaptureMedia { get; set; } = true;
    public bool RequireApproval { get; set; } = true;
    public string SaveDir { get; set; } = "";
}

public sealed class StatsDto
{
    public ulong ActiveSpeed { get; set; }
    public uint ActiveCount { get; set; }
    public uint QueuedCount { get; set; }
    public uint PendingCount { get; set; }
    public ulong TotalDownloaded { get; set; }
    public ulong FreeDisk { get; set; }
}

public sealed class EngineDto
{
    public bool Running { get; set; }
    public uint Connections { get; set; }
    public string Host { get; set; } = "";
}
