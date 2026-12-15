## All features


- **Providers**: Put.io, and Real-Debrid as an experimental second provider, alone or side by side ([details](real-debrid.md))
- **Fast Downloads**: Concurrent downloads with configurable workers
- **Bandwidth Schedules**: download limits by time of day and day of week, plus Pause or Slow for an hour from the Status page ([details](configuration.md#bandwidth-schedules))
- **Download Verification**: each download is checked against Put.io's CRC32 (or size) before it is finished, bad copies are downloaded again, and a "Verify everything" run checks files already on disk ([details](configuration.md#download-verification))
- **Resumable Downloads**: Automatic resume for interrupted downloads using range requests
- **Streaming Downloads**: Efficient buffered streaming with minimal memory usage
- **Smart Progress Logging**: Size-based progress intervals with single-threshold logging (every 50% for 500MB+, 33% for 1GB+, 20% for 5GB+, 10% for 10GB+, 7% for 15GB+, 5% for 20GB+, 1% for 50GB+)
- **Empty Directory Cleanup**: Enhanced detection and tracking with 5-scan threshold for automatic deletion of empty folders
- **Put.io Empty-Folder Cleanup**: Remove empty folders from your Put.io account once a day or on demand, from the CLI, API or web UI ([details](advanced.md#putio-empty-folder-cleanup))
- **Put.io Storage**: see what fills your Put.io account, get warned when free space runs low, and free space by deleting the oldest files already downloaded, with a preview first ([details](advanced.md#putio-storage))
- **Smart Filtering**: Whitelist/blacklist patterns with glob support
- **Executable Guard**: Executables and installers on Put.io (`.exe`, `.msi`, `.bat`, ...) are never downloaded; configurable with `blocked_extensions`
- **Folder Rules**: Per-folder type presets (video, audio, ebooks, no binaries, or your own), skip a folder, or delete blocked files from Put.io; child folders inherit
- **Transfer Management**: Add torrents from files or magnet links
- **Radarr / Sonarr**: acts as their Transmission download client: Put.io transfer, local download, progress, completion and blocklisting of failed releases. Also answers the qBittorrent Web API for autobrr, cross-seed and phone apps ([details](radarr-and-sonarr.md#radarr-and-sonarr))
- **Release check**: fake releases (an `.exe` posing as a movie, a locked `.7z`) are rejected before they reach Put.io or the NAS ([details](release-check.md#release-check))
- **Watch Mode**: Automatically upload .torrent and .magnet files from watched directories with smart deduplication
- **Post-Processing**: Archive or delete processed torrent files after upload
- **Advanced Daemon**: Unified daemon with live log-level changes and graceful worker scaling
- **Prometheus Metrics**: Sync, download, watch-folder, API and database metrics on `:9742/metrics`
- **Media Server**: show downloaded files, and optionally a Put.io folder, to TVs, VLC and Kodi on your home network over DLNA / UPnP ([details](media-server.md#media-server))
- **Web UI**: status, queue, Put.io browser, transfers, history, stats and settings in the browser on `:15432`, behind a token ([Web UI](web-ui.md#web-ui))
- **Statistics & History**: Track download stats and view history
- **File Management**: List, download, and delete files on Put.io
- **SQLite Database**: Local state tracking for downloads and history
- **Progress Tracking**: Multiple progress bar styles with speed and ETA
