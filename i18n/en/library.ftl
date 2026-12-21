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
library-column-version = Version
library-column-layout = Objects / channels
library-column-duration = Duration
library-back = Back
library-album-position = Album { $index } of { $total }
library-shuffle-play = Shuffle play
library-play-all = Play all
library-titles-from-file-names = { $count ->
    [one] { $count } title is the file name
   *[other] { $count } titles are file names
}
library-songs-with-versions = { $count ->
    [one] { $count } song has more than one version
   *[other] { $count } songs have more than one version
}
library-not-found = This is no longer in the library.
library-versions = Versions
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
library-search-hint = Title, artist, album or codec…
library-search-empty = Type to search every song in the library.
library-copies = { $count ->
    [one] { $count } identical copy not listed
   *[other] { $count } identical copies not listed
}
library-version-default = First version
library-version-hint = Which version every song plays when it has one in this codec

## Edit info and favourites (stage 4).
edit-info = Edit info…
edit-song-title = Edit song info
edit-album-title = Edit album info
edit-album-artist = Album artist
edit-inferred-artist = { $artist } (inferred, type to confirm)
edit-disc = Disc
edit-track = Track
edit-note = Saved in the library; the audio files are not changed. Clear a field to use the file's own value.
edit-unidentified = Editing is available once all versions have been scanned.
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
favourite-unidentified = Wait until all versions have been scanned to change favourites.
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

library-manage-versions = Manage versions and files
library-version-current = Current version
library-version-playing = Playing
library-version-copy = Identical copy
library-copy-path = Copy path
library-remove-file = Remove from library
library-trash-file = Move to Trash
library-remove-confirm = Remove just this file from the library? The source file and playlists will be kept. Scans will skip this path until you add the file manually.
library-trash-confirm = Move this source file to the system Trash? It will also be removed from the library and all playlists. Other files will be kept.
library-file-removed = Removed from the library. The file and playlists were kept.
library-file-trashed = File moved to Trash and removed from the library and playlists.
library-versions-close = Close
library-file-unavailable = File unavailable
