using FlowGet.WinUI.Models;
using FlowGet.WinUI.ViewModels;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Graphics;
using Windows.Storage.Pickers;

namespace FlowGet.WinUI;

public sealed partial class MainWindow : Window
{
    public MainViewModel ViewModel { get; }
    private bool _isClosing;
    private bool _initialized;

    public MainWindow()
    {
        ViewModel = new MainViewModel(DispatcherQueue.GetForCurrentThread());
        InitializeComponent();
        var hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        var windowId = Microsoft.UI.Win32Interop.GetWindowIdFromWindow(hwnd);
        AppWindow.GetFromWindowId(windowId).Resize(new SizeInt32(1280, 820));
        RootGrid.DataContext = ViewModel;
        DownloadList.ItemsSource = ViewModel.VisibleDownloads;
        ViewModel.PropertyChanged += ViewModel_PropertyChanged;
        ViewModel.DownloadsUpdated += ViewModel_DownloadsUpdated;
        Closed += MainWindow_Closed;
        _initialized = true;
        NavView.SelectedItem = NavView.MenuItems.OfType<NavigationViewItem>().FirstOrDefault(x => (x.Tag?.ToString() ?? "") == "all");
        _ = InitializeAsync();
    }

    private async Task InitializeAsync()
    {
        try
        {
            await ViewModel.LoadAsync();
            UpdateWindowState();
        }
        catch (Exception ex)
        {
            await ShowMessageAsync("Could not start FlowGet", ex.Message);
        }
    }

    private async void MainWindow_Closed(object sender, WindowEventArgs args)
    {
        if (_isClosing) return;
        _isClosing = true;
        ViewModel.PropertyChanged -= ViewModel_PropertyChanged;
        ViewModel.DownloadsUpdated -= ViewModel_DownloadsUpdated;
        await ViewModel.DisposeAsync();
    }

    private void ViewModel_PropertyChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(MainViewModel.SelectedDownload) or nameof(MainViewModel.HasSelection))
            UpdateSelectionState();
        if (e.PropertyName is nameof(MainViewModel.StatusMessage) or nameof(MainViewModel.SpeedSummary))
            UpdateStatusBar();
    }

    private void ViewModel_DownloadsUpdated(object? sender, EventArgs e) => UpdateWindowState();

    private void UpdateWindowState()
    {
        UpdateSelectionState();
        UpdateStatusBar();
        EmptyState.Visibility = ViewModel.VisibleDownloads.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        EmptyTitle.Text = ViewModel.Downloads.Count == 0
            ? "No downloads yet"
            : SearchBox.Text.Length > 0 ? "No matching downloads" : "No downloads here";
        DownloadCountText.Text = $"{ViewModel.Downloads.Count} downloads";
    }

    private void UpdateSelectionState()
    {
        var selected = ViewModel.SelectedDownload;
        if (!ReferenceEquals(DownloadList.SelectedItem, selected)) DownloadList.SelectedItem = selected;
        DetailsPane.DataContext = selected;
        DetailsPane.Visibility = selected is null ? Visibility.Collapsed : Visibility.Visible;
        ApprovalButton.Visibility = selected?.NeedsApproval == true ? Visibility.Visible : Visibility.Collapsed;
        RejectButton.Visibility = selected?.NeedsApproval == true ? Visibility.Visible : Visibility.Collapsed;
        PauseButton.Visibility = selected?.Status is "starting" or "downloading" ? Visibility.Visible : Visibility.Collapsed;
        StartButton.Visibility = selected?.Status is "queued" or "paused" ? Visibility.Visible : Visibility.Collapsed;
        RetryButton.Visibility = selected?.Status == "failed" ? Visibility.Visible : Visibility.Collapsed;
        CancelButton.Visibility = selected?.Status is "queued" or "pendingApproval" or "starting" or "downloading" or "paused" ? Visibility.Visible : Visibility.Collapsed;
        RemoveButton.Visibility = selected?.Status is "completed" or "failed" or "cancelled" ? Visibility.Visible : Visibility.Collapsed;
        DownloadErrorText.Visibility = string.IsNullOrWhiteSpace(selected?.Error) ? Visibility.Collapsed : Visibility.Visible;
    }

    private void UpdateStatusBar()
    {
        StatusText.Text = ViewModel.StatusMessage;
        SpeedText.Text = ViewModel.SpeedSummary;
    }

    private void NavView_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (!_initialized || args.SelectedItem is not NavigationViewItem item) return;
        var filter = item.Tag?.ToString() ?? "all";
        if (filter == "settings")
        {
            _ = ShowSettingsAsync();
            NavView.SelectedItem = NavView.MenuItems.OfType<NavigationViewItem>().FirstOrDefault(x => (x.Tag?.ToString() ?? "") == "all");
            return;
        }

        ViewModel.SetFilter(filter);
        PageTitle.Text = item.Content?.ToString() ?? "All downloads";
        PageSubtitle.Text = filter switch
        {
            "active" => "Transfers currently in progress",
            "queued" => "Downloads waiting to start",
            "pending" => "Review captured links before they start",
            "completed" => "Successfully finished downloads",
            "paused" => "Transfers paused by you",
            "failed" => "Downloads that need another try",
            "cancelled" => "Transfers you cancelled or rejected",
            _ => "Manage, inspect and resume your transfers"
        };
        UpdateWindowState();
    }

    private async void NewDownload_Click(object sender, RoutedEventArgs e)
    {
        var panel = new StackPanel { Spacing = 10 };
        var urlBox = new TextBox { PlaceholderText = "https://example.com/file.zip", Header = "Download URL" };
        var nameBox = new TextBox { PlaceholderText = "Optional", Header = "Save as" };
        panel.Children.Add(urlBox);
        panel.Children.Add(nameBox);
        var dialog = new ContentDialog
        {
            Title = "New download",
            Content = panel,
            PrimaryButtonText = "Add to queue",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = RootGrid.XamlRoot
        };
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
        if (!Uri.TryCreate(urlBox.Text.Trim(), UriKind.Absolute, out var uri) || uri.Scheme is not ("http" or "https"))
        {
            await ShowMessageAsync("Invalid URL", "Enter a valid HTTP or HTTPS download URL.");
            return;
        }

        try
        {
            await ViewModel.AddDownloadAsync(uri.ToString(), string.IsNullOrWhiteSpace(nameBox.Text) ? null : nameBox.Text.Trim());
            SearchBox.Text = string.Empty;
            ViewModel.SetSearch(string.Empty);
            ViewModel.SetFilter("all");
            NavView.SelectedItem = NavView.MenuItems.OfType<NavigationViewItem>().FirstOrDefault(x => (x.Tag?.ToString() ?? "") == "all");
            UpdateWindowState();
        }
        catch (Exception ex) { await ShowMessageAsync("Could not add download", ex.Message); }
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e)
    {
        try { await ViewModel.RefreshAsync(); }
        catch (Exception ex) { await ShowMessageAsync("Refresh failed", ex.Message); }
    }

    private void SearchBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (!_initialized) return;
        ViewModel.SetSearch(SearchBox.Text);
        UpdateWindowState();
    }

    private void DownloadList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_initialized) return;
        ViewModel.SelectedDownload = DownloadList.SelectedItem as DownloadItem;
    }

    private async void ApproveSelected_Click(object sender, RoutedEventArgs e) => await RunActionAsync(() => ViewModel.StartSelectedAsync(), "Could not approve download");
    private async void RejectSelected_Click(object sender, RoutedEventArgs e) => await RunActionAsync(() => ViewModel.RejectSelectedAsync(), "Could not reject download");
    private async void PauseSelected_Click(object sender, RoutedEventArgs e) => await RunActionAsync(() => ViewModel.PauseSelectedAsync(), "Could not pause download");
    private async void StartSelected_Click(object sender, RoutedEventArgs e) => await RunActionAsync(() => ViewModel.StartSelectedAsync(), "Could not start download");
    private async void RetrySelected_Click(object sender, RoutedEventArgs e) => await RunActionAsync(() => ViewModel.RetrySelectedAsync(), "Could not retry download");
    private async void CancelSelected_Click(object sender, RoutedEventArgs e) => await RunActionAsync(() => ViewModel.CancelSelectedAsync(), "Could not cancel download");

    private async void RemoveSelected_Click(object sender, RoutedEventArgs e)
    {
        var dialog = new ContentDialog
        {
            Title = "Remove this download?",
            Content = "This removes the download record from FlowGet. Any file already on disk will be kept.",
            PrimaryButtonText = "Remove record",
            CloseButtonText = "Keep it",
            DefaultButton = ContentDialogButton.Close,
            XamlRoot = RootGrid.XamlRoot
        };
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
        await RunActionAsync(() => ViewModel.RemoveSelectedAsync(), "Could not remove download");
    }

    private async void RevealSelected_Click(object sender, RoutedEventArgs e) => await RunActionAsync(() => ViewModel.RevealSelectedAsync(), "Could not open download folder");

    private void CloseDetails_Click(object sender, RoutedEventArgs e)
    {
        ViewModel.SelectedDownload = null;
        DownloadList.SelectedItem = null;
    }

    private async Task RunActionAsync(Func<Task> action, string title)
    {
        try { await action(); }
        catch (Exception ex) { await ShowMessageAsync(title, ex.Message); }
    }

    private async Task ShowSettingsAsync()
    {
        var current = ViewModel.Settings;
        var folderBox = new TextBox { Header = "Download folder", Text = current.SaveDir, PlaceholderText = "Choose a folder" };
        var browseButton = new Button { Content = "Browse…", HorizontalAlignment = HorizontalAlignment.Right };
        browseButton.Click += async (_, _) =>
        {
            var picker = new FolderPicker();
            picker.FileTypeFilter.Add("*");
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
            var folder = await picker.PickSingleFolderAsync();
            if (folder is not null) folderBox.Text = folder.Path;
        };
        var maxConnections = new NumberBox
        {
            Header = "Maximum connections per download",
            Minimum = 1,
            Maximum = 32,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline,
            Value = current.MaxConnections
        };
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(folderBox);
        panel.Children.Add(browseButton);
        panel.Children.Add(maxConnections);
        var dialog = new ContentDialog
        {
            Title = "Settings",
            Content = panel,
            PrimaryButtonText = "Save",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = RootGrid.XamlRoot
        };
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
        if (string.IsNullOrWhiteSpace(folderBox.Text))
        {
            await ShowMessageAsync("Invalid folder", "Choose a download folder before saving.");
            return;
        }
        if (!double.IsFinite(maxConnections.Value) || maxConnections.Value != Math.Truncate(maxConnections.Value))
        {
            await ShowMessageAsync("Invalid connection limit", "Enter a whole number from 1 to 32.");
            return;
        }
        try
        {
            var updated = new SettingsDto
            {
                Theme = current.Theme, Accent = current.Accent, Density = current.Density,
                MaxConnections = (uint)Math.Clamp(maxConnections.Value, 1, 32),
                GlobalSpeedLimit = current.GlobalSpeedLimit, Locale = current.Locale,
                AutoStart = current.AutoStart, CaptureLinks = current.CaptureLinks,
                CaptureMedia = current.CaptureMedia, RequireApproval = current.RequireApproval,
                SaveDir = folderBox.Text.Trim()
            };
            await ViewModel.UpdateSettingsAsync(updated);
        }
        catch (Exception ex) { await ShowMessageAsync("Could not save settings", ex.Message); }
    }

    private async Task ShowMessageAsync(string title, string message)
    {
        if (_isClosing || RootGrid.XamlRoot is null) return;
        var dialog = new ContentDialog
        {
            Title = title,
            Content = message,
            CloseButtonText = "OK",
            XamlRoot = RootGrid.XamlRoot
        };
        await dialog.ShowAsync();
    }
}
