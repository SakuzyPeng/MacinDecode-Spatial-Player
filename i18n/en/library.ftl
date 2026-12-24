# The library pages: albums, songs, artists and search.
library-various-artists = Various artists
library-unknown-artist = Unknown artist
library-unknown-album = Unknown album
library-filter-all = All { $count }
library-filter-all-plain = All
library-filter-demo = Demo
library-view-posters = Posters
library-view-list = List
library-empty-title = Your library is empty
library-empty-body = Add a folder to scan, add files to a playlist, or hear the built-in demo.
library-play-demo = Play the demo
library-demo-tag = Built-in demo
library-column-number = #
library-column-title = Title
library-column-album = Album
library-column-albums = Albums
library-column-artist = Artist
library-column-year = Year
library-column-genre = Genre
library-column-songs = Songs
library-column-layout = Objects / channels
library-column-duration = Duration
library-back = Back
library-album-position = Album { $index } of { $total }
library-shuffle-play = Shuffle play
library-play-all = Play all
library-not-found = This is no longer in the library.
library-song-count = { $count ->
    [one] { $count } song
   *[other] { $count } songs
}
library-album-count = { $count ->
    [one] { $count } album
   *[other] { $count } albums
}
library-missing-count = { $count ->
    [one] { $count } file missing
   *[other] { $count } files missing
}
library-order-album = Album order
library-order-title = Title
library-order-artist = Artist
library-search-hint = Title, file, artist or codec…
library-search-empty = Type to search every song in the library.

## Edit info and favourites (stage 4).
edit-info = Edit info…
edit-song-title = Edit song info
edit-album-title = Edit album info
edit-album-artist = Album artist
edit-inferred-artist = { $artist } (inferred, type to confirm)
edit-disc = Disc
edit-track = Track
edit-note = Saved in the library; the audio files are not changed. Clear a field to use the file's own value.
edit-unidentified = Wait for this file to finish scanning before editing.
edit-partly-unidentified = { $count ->
    [one] One song has not been read whole yet and keeps its own values.
   *[other] { $count } songs have not been read whole yet and keep their own values.
}
edit-invalid-number = Year, disc and track are whole numbers above zero.
edit-file-value = The file's value
edit-revert-all = Revert all edits
edit-save = Save
edit-saved = Edits saved in the library. Audio files are unchanged.
edit-reverted = Edits reverted to the original file values.
edit-cancel = Cancel
favourite-add = Add to favourites
favourite-remove = Remove from favourites
favourite-unidentified = Wait for the selected files to finish scanning.
favourites-empty = No favourites here yet. Right-click a song, or use the bookmark on an album or an artist.

library-artist-by-count = Songs ↓
library-artist-by-name = Name ↑
library-artist-saved = Favourited
library-artist-save = Favourite
library-all-works = All releases
library-no-artists = No artists yet

library-all-codecs = All formats
library-play-results = Play results
library-related-albums = Related albums · { $count }
library-search-available = { $count } searchable tracks
library-search-none = No songs match “{ $query }”
library-clear-search = Clear search

library-column-codecs = Codecs

library-copy-path = Copy path
library-remove-file = Remove from library
library-trash-file = Move to Trash
library-remove-confirm = Remove the selected files from the library ({ $count })? Source files and playlists will be kept. Scans will skip these paths until you add the files manually.
library-trash-confirm = Move the selected source files to the system Trash ({ $count })? They will also be removed from the library and every playlist.
library-file-removed = Removed from the library. The file and playlists were kept.
library-file-trashed = Moved to Trash and removed from the library and all playlists.
library-versions-close = Close
library-file-unavailable = File unavailable
library-column-filename = File name
library-column-bitrate = Bit rate
library-column-codec = Codec
library-column-files = Files
library-file-count = { $count ->
    [one] One file
   *[other] { $count } files
}
library-play-selection = Play selection
library-add-to-playlist = Add to playlist
library-create-add = New playlist and add…
library-audition = Play another version
library-remove-from-list = Remove from this playlist
library-selection-hint = Right-click for actions · Esc to clear
library-unavailable-count = Unavailable · { $count }
library-skipped-files = Skipped { $count } unavailable or unverified files.
library-removal-title = Some files were not removed
library-removal-failed = Removed { $done }, failed { $failed }
