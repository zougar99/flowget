using System.Diagnostics;
using System.Text.Json;
using FlowGet.WinUI.Models;

namespace FlowGet.WinUI.Services;

/// <summary>
/// Owns one private Rust backend child process. Requests and responses are
/// newline-delimited JSON on redirected stdio; no localhost port is opened.
/// </summary>
public sealed class RustBackendClient : IAsyncDisposable
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNameCaseInsensitive = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    };

    private readonly SemaphoreSlim _requestLock = new(1, 1);
    private Process? _process;
    private long _nextId;

    public async Task StartAsync(CancellationToken cancellationToken = default)
    {
        if (_process is { HasExited: false }) return;

        var executable = Path.Combine(AppContext.BaseDirectory, "flowget-backend.exe");
        if (!File.Exists(executable))
            throw new FileNotFoundException("FlowGet's Rust engine was not found beside the application.", executable);

        var startInfo = new ProcessStartInfo(executable)
        {
            WorkingDirectory = AppContext.BaseDirectory,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        _process = new Process { StartInfo = startInfo, EnableRaisingEvents = true };
        if (!_process.Start()) throw new InvalidOperationException("Could not start the Rust download engine.");

        // Drain diagnostics so a full stderr pipe can never stall the worker.
        _ = _process.StandardError.ReadToEndAsync(cancellationToken);
        await Task.Yield();
        cancellationToken.ThrowIfCancellationRequested();
    }

    public Task<BootstrapDto> BootstrapAsync(CancellationToken cancellationToken = default) =>
        SendAsync<BootstrapDto>("bootstrap", new { }, cancellationToken);

    public Task<List<DownloadDto>> GetDownloadsAsync(CancellationToken cancellationToken = default) =>
        SendAsync<List<DownloadDto>>("get_downloads", new { }, cancellationToken);

    public Task<DownloadDto> AddDownloadAsync(string url, string? name, CancellationToken cancellationToken = default) =>
        SendAsync<DownloadDto>("add_download", new { url, source = "manual", name }, cancellationToken);

    public Task<SettingsDto> UpdateSettingsAsync(SettingsDto settings, CancellationToken cancellationToken = default) =>
        SendAsync<SettingsDto>("update_settings", new { patch = settings }, cancellationToken);

    public Task StartItemsAsync(IEnumerable<string> ids, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("start_items", new { ids = ids.ToArray() }, cancellationToken);

    public Task ResumeItemsAsync(IEnumerable<string> ids, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("resume_items", new { ids = ids.ToArray() }, cancellationToken);

    public Task PauseItemsAsync(IEnumerable<string> ids, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("pause_items", new { ids = ids.ToArray() }, cancellationToken);

    public Task ApproveItemsAsync(IEnumerable<string> ids, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("approve_items", new { ids = ids.ToArray() }, cancellationToken);

    public Task RejectItemsAsync(IEnumerable<string> ids, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("reject_items", new { ids = ids.ToArray() }, cancellationToken);

    public Task CancelItemsAsync(IEnumerable<string> ids, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("cancel_items", new { ids = ids.ToArray() }, cancellationToken);

    public Task RetryItemsAsync(IEnumerable<string> ids, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("retry_items", new { ids = ids.ToArray() }, cancellationToken);

    public Task DeleteItemsAsync(IEnumerable<string> ids, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("delete_items", new { ids = ids.ToArray(), deleteFile = false }, cancellationToken);

    public Task RevealPathAsync(string path, CancellationToken cancellationToken = default) =>
        SendAsync<object?>("reveal_path", new { path }, cancellationToken);

    private async Task<T> SendAsync<T>(string command, object args, CancellationToken cancellationToken)
    {
        await _requestLock.WaitAsync(cancellationToken);
        try
        {
            var process = _process;
            if (process is null || process.HasExited)
                throw new InvalidOperationException("The Rust download engine is not running.");

            var id = Interlocked.Increment(ref _nextId);
            var request = JsonSerializer.Serialize(new { id, command, args }, JsonOptions);
            await process.StandardInput.WriteLineAsync(request.AsMemory(), cancellationToken);
            await process.StandardInput.FlushAsync(cancellationToken);

            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
            timeout.CancelAfter(TimeSpan.FromSeconds(12));
            var line = await process.StandardOutput.ReadLineAsync(timeout.Token);
            if (line is null) throw new EndOfStreamException("The Rust engine closed its response stream.");

            using var response = JsonDocument.Parse(line);
            var root = response.RootElement;
            if (root.TryGetProperty("id", out var responseId) && responseId.GetInt64() != id)
                throw new InvalidDataException("The Rust engine returned a mismatched response id.");
            if (root.TryGetProperty("error", out var error) && error.ValueKind != JsonValueKind.Null)
                throw new InvalidOperationException(error.GetString() ?? "The Rust engine refused the request.");

            if (typeof(T) == typeof(object)) return default!;
            if (!root.TryGetProperty("result", out var result))
                throw new InvalidDataException("The Rust engine response did not contain a result.");
            return JsonSerializer.Deserialize<T>(result.GetRawText(), JsonOptions)
                ?? throw new InvalidDataException("The Rust engine returned an empty result.");
        }
        finally
        {
            _requestLock.Release();
        }
    }

    public async ValueTask DisposeAsync()
    {
        var process = _process;
        _process = null;
        if (process is null) return;

        try { process.StandardInput.Close(); } catch { /* The child may already have exited. */ }
        try { await process.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(6)); }
        catch (TimeoutException)
        {
            try { process.Kill(entireProcessTree: true); } catch { /* Best-effort shutdown. */ }
        }
        process.Dispose();
        _requestLock.Dispose();
    }
}
