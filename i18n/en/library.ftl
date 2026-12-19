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
library-search-hint = Title, artist or album
library-search-empty = Type to search every song in the library.
library-copies = { $count ->
    [one] { $count } identical copy not listed
   *[other] { $count } identical copies not listed
}
library-version-default = First version
library-version-hint = Which version every song plays when it has one in this codec
