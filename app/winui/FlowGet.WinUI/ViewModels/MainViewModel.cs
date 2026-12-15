using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Runtime.CompilerServices;
using Microsoft.UI.Dispatching;
using FlowGet.WinUI.Models;
using FlowGet.WinUI.Services;

namespace FlowGet.WinUI.ViewModels;

public sealed class MainViewModel : INotifyPropertyChanged, IAsyncDisposable
{
    private readonly RustBackendClient _backend = new();
    private readonly DispatcherQueue _dispatcher;
    private readonly CancellationTokenSource _lifetime = new();
    private Task? _refreshTask;
    private DownloadItem? _selectedDownload;
    private string _filter = "all";
    private string _searchText = "";
    private string _statusMessage = "Connecting to the Rust download engine…";
    private string _speedSummary = "0 B/s";
    private string _completedSummary = "0 completed";
    private string _queueSummary = "0 queued";
    private string _approvalSummary = "0 need approval";
    private bool _isLoading = true;
    private SettingsDto _settings = new();

    public MainViewModel(DispatcherQueue dispatcher) => _dispatcher = dispatcher;

    public ObservableCollection<DownloadItem> Downloads { get; } = [];
    public ObservableCollection<DownloadItem> VisibleDownloads { get; } = [];

    public DownloadItem? SelectedDownload
    {
        get => _selectedDownload;
        set { if (ReferenceEquals(_selectedDownload, value)) return; _selectedDownload = value; OnPropertyChanged(); OnPropertyChanged(nameof(HasSelection)); }
    }

    public bool HasSelection => SelectedDownload is not null;
    public string StatusMessage { get => _statusMessage; private set => Set(ref _statusMessage, value); }
    public string SpeedSummary { get => _speedSummary; private set => Set(ref _speedSummary, value); }
    public string CompletedSummary { get => _completedSummary; private set => Set(ref _completedSummary, value); }
    public string QueueSummary { get => _queueSummary; private set => Set(ref _queueSummary, value); }
    public string ApprovalSummary { get => _approvalSummary; private set => Set(ref _approvalSummary, value); }
    public bool IsLoading { get => _isLoading; private set => Set(ref _isLoading, value); }
    public SettingsDto Settings { get => _settings; private set => Set(ref _settings, value); }
    public event EventHandler? DownloadsUpdated;

    public async Task LoadAsync(CancellationToken cancellationToken = default)
    {
        await _backend.StartAsync(cancellationToken);
        var bootstrap = await _backend.BootstrapAsync(cancellationToken);
        await DispatchAsync(() =>
        {
            Settings = bootstrap.Settings;
            SyncDownloads(bootstrap.Downloads);
            UpdateSummary(bootstrap.Stats);
            StatusMessage = bootstrap.Engine.Running ? "Rust download engine ready" : "Engine is waiting";
            IsLoading = false;
        });
        _refreshTask = RefreshLoopAsync(_lifetime.Token);
    }

    public void SetFilter(string filter)
    {
        _filter = filter;
        ApplyFilter();
    }

    public void SetSearch(string text)
    {
        _searchText = text.Trim();
        ApplyFilter();
    }

    public async Task RefreshAsync(CancellationToken cancellationToken = default)
    {
        var downloads = await _backend.GetDownloadsAsync(cancellationToken);
        await DispatchAsync(() =>
        {
            SyncDownloads(downloads);
            UpdateSummary(null);
        });
    }

    public async Task AddDownloadAsync(string url, string? name, CancellationToken cancellationToken = default)
    {
        await _backend.AddDownloadAsync(url.Trim(), string.IsNullOrWhiteSpace(name) ? null : name.Trim(), cancellationToken);
        await RefreshAsync(cancellationToken);
        SetFilter("queued");
        StatusMessage = "Download added to the queue";
    }

    public async Task StartSelectedAsync(CancellationToken cancellationToken = default)
    {
        if (SelectedDownload is null) return;
        if (SelectedDownload.NeedsApproval)
            await _backend.ApproveItemsAsync([SelectedDownload.Id], cancellationToken);
        else if (SelectedDownload.Status == "queued")
            await _backend.StartItemsAsync([SelectedDownload.Id], cancellationToken);
        else
            await _backend.ResumeItemsAsync([SelectedDownload.Id], cancellationToken);
        await RefreshAsync(cancellationToken);
    }

    public async Task PauseSelectedAsync(CancellationToken cancellationToken = default)
    {
        if (SelectedDownload is null) return;
        await _backend.PauseItemsAsync([SelectedDownload.Id], cancellationToken);
        await RefreshAsync(cancellationToken);
    }

    public async Task RejectSelectedAsync(CancellationToken cancellationToken = default)
    {
        if (SelectedDownload is null) return;
        await _backend.RejectItemsAsync([SelectedDownload.Id], cancellationToken);
        SelectedDownload = null;
        await RefreshAsync(cancellationToken);
    }

    public async Task RevealSelectedAsync(CancellationToken cancellationToken = default)
    {
        if (SelectedDownload is null) return;
        await _backend.RevealPathAsync(SelectedDownload.SaveDir, cancellationToken);
    }

    public async Task CancelSelectedAsync(CancellationToken cancellationToken = default)
    {
        if (SelectedDownload is null) return;
        await _backend.CancelItemsAsync([SelectedDownload.Id], cancellationToken);
        SelectedDownload = null;
        await RefreshAsync(cancellationToken);
    }

    public async Task RetrySelectedAsync(CancellationToken cancellationToken = default)
    {
        if (SelectedDownload is null) return;
        var id = SelectedDownload.Id;
        await _backend.RetryItemsAsync([id], cancellationToken);
        await _backend.StartItemsAsync([id], cancellationToken);
        await RefreshAsync(cancellationToken);
    }

    public async Task RemoveSelectedAsync(CancellationToken cancellationToken = default)
    {
        if (SelectedDownload is null) return;
        await _backend.DeleteItemsAsync([SelectedDownload.Id], cancellationToken);
        SelectedDownload = null;
        await RefreshAsync(cancellationToken);
    }

    public async Task UpdateSettingsAsync(SettingsDto settings, CancellationToken cancellationToken = default)
    {
        Settings = await _backend.UpdateSettingsAsync(settings, cancellationToken);
        StatusMessage = "Settings saved";
    }

    private async Task RefreshLoopAsync(CancellationToken cancellationToken)
    {
        using var timer = new PeriodicTimer(TimeSpan.FromMilliseconds(650));
        try
        {
            while (await timer.WaitForNextTickAsync(cancellationToken))
            {
                try { await RefreshAsync(cancellationToken); }
                catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { break; }
                catch (Exception error)
                {
                    await DispatchAsync(() => StatusMessage = $"Engine update missed: {error.Message}");
                }
            }
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { }
    }

    private void SyncDownloads(IEnumerable<DownloadDto> source)
    {
        var incoming = source.ToList();
        var byId = Downloads.ToDictionary(item => item.Id);
        var incomingIds = incoming.Select(dto => dto.Id).ToHashSet(StringComparer.Ordinal);

        for (var index = Downloads.Count - 1; index >= 0; index--)
            if (!incomingIds.Contains(Downloads[index].Id)) Downloads.RemoveAt(index);

        for (var index = 0; index < incoming.Count; index++)
        {
            var dto = incoming[index];
            if (byId.TryGetValue(dto.Id, out var existing))
            {
                existing.Update(dto);
                var oldIndex = Downloads.IndexOf(existing);
                if (oldIndex != index && oldIndex >= 0) Downloads.Move(oldIndex, Math.Min(index, Downloads.Count - 1));
            }
            else
            {
                Downloads.Insert(Math.Min(index, Downloads.Count), new DownloadItem(dto));
            }
        }

        if (SelectedDownload is not null)
            SelectedDownload = Downloads.FirstOrDefault(item => item.Id == SelectedDownload.Id);
        ApplyFilter();
        DownloadsUpdated?.Invoke(this, EventArgs.Empty);
    }

    private void ApplyFilter()
    {
        var filtered = Downloads.Where(item => MatchesFilter(item) &&
            (_searchText.Length == 0 || item.Name.Contains(_searchText, StringComparison.OrdinalIgnoreCase) ||
             item.Url.Contains(_searchText, StringComparison.OrdinalIgnoreCase))).ToList();
        // Keep existing rows (and the selected item) stable during the 650 ms refresh.
        for (var index = VisibleDownloads.Count - 1; index >= 0; index--)
            if (!filtered.Contains(VisibleDownloads[index])) VisibleDownloads.RemoveAt(index);
        for (var index = 0; index < filtered.Count; index++)
        {
            var oldIndex = VisibleDownloads.IndexOf(filtered[index]);
            if (oldIndex < 0) VisibleDownloads.Insert(index, filtered[index]);
            else if (oldIndex != index) VisibleDownloads.Move(oldIndex, index);
        }
        OnPropertyChanged(nameof(VisibleDownloads));
    }

    private bool MatchesFilter(DownloadItem item) => _filter switch
    {
        "active" => item.IsActive,
        "queued" => item.Status == "queued",
        "pending" => item.Status == "pendingApproval",
        "completed" => item.Status == "completed",
        "failed" => item.Status == "failed",
        "paused" => item.Status == "paused",
        "cancelled" => item.Status == "cancelled",
        _ => true,
    };

    private void UpdateSummary(StatsDto? stats)
    {
        var active = Downloads.Where(item => item.IsActive).ToList();
        SpeedSummary = DownloadItem.FormatBytes(stats?.ActiveSpeed ?? (ulong)active.Sum(item => (double)item.Speed)) + "/s";
        QueueSummary = $"{stats?.QueuedCount ?? (uint)Downloads.Count(item => item.Status == "queued")} queued";
        ApprovalSummary = $"{stats?.PendingCount ?? (uint)Downloads.Count(item => item.NeedsApproval)} need approval";
        CompletedSummary = $"{Downloads.Count(item => item.Status == "completed")} completed";
    }

    private Task DispatchAsync(Action action)
    {
        if (_dispatcher.HasThreadAccess)
        {
            action();
            return Task.CompletedTask;
        }
        var completion = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        if (!_dispatcher.TryEnqueue(() =>
        {
            try { action(); completion.SetResult(); }
            catch (Exception error) { completion.SetException(error); }
        })) completion.SetException(new InvalidOperationException("The UI dispatcher is no longer available."));
        return completion.Task;
    }

    private bool Set<T>(ref T field, T value, [CallerMemberName] string? name = null)
    {
        if (EqualityComparer<T>.Default.Equals(field, value)) return false;
        field = value;
        OnPropertyChanged(name);
        return true;
    }

    public event PropertyChangedEventHandler? PropertyChanged;
    private void OnPropertyChanged([CallerMemberName] string? name = null) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));

    public async ValueTask DisposeAsync()
    {
        _lifetime.Cancel();
        if (_refreshTask is not null)
        {
            try { await _refreshTask; } catch (OperationCanceledException) { }
        }
        await _backend.DisposeAsync();
        _lifetime.Dispose();
    }
}
