# Organise TV and movies

The Put.io page's **Organise** panel can move streamed files into tidy TV and movie folders
and rename them, so Plex and Jellyfin find them. Every move is planned first and made
only when you tick it and press **Apply** (or at once with `apply = "auto"`). **Undo** puts a
file back.

It works on files kept on Put.io by [stream mode](media-server.md). A target folder outside
stream mode is refused, so a move never makes the next sync download the file.

```toml
[organise]
tv = true
tv_folder = "TV Shows"   # from the Put.io root
movies = true
movies_folder = "Movies"
apply = "preview"        # or "auto"
use_plugins = true
```

## TV shows

Episodes go into `TV Shows/Show/Season NN/` and are named `Show - S02E05 - Title.mkv`, read
from the release name (season packs, `1x05`, `S01E01E02`, years and subtitle languages
included). **Find files** plans moves for files streamed before you turned it on.
**Undo** puts the file back in its folder under its old name. Plugins' folder and rename
rules win when `use_plugins` is on.

## Movies

Films go into `Movies/Movie (Year)/Movie (Year).mkv`. A file with an obfuscated name takes
the film from its release folder; `CD2` becomes `- part2`. Trailers, featurettes,
behind-the-scenes, deleted scenes and interviews go into the film's `Trailers`,
`Featurettes`, `Behind The Scenes`, `Deleted Scenes` or `Interviews` folder, which Plex and
Jellyfin read as extras. Samples are never moved. Names without a year are left alone.
