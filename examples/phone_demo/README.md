# phone_demo

Apps in the game's own phone, built from the phone's native parts with FasterMP's
`phone.*` API. There is no web page: every word, row and icon is the game's UI
showing what the script gives it.

Copy the folder into the server's `resources`, then `refresh` and
`start phone_demo`. Open the phone (arrow up): two new tiles are on the home
screen.

## Demo (borrows the Settings screen)

| Part | Where | API |
|---|---|---|
| Tile with its own icon | home screen | `phone.app_add`, `phone.picture`, `phone.app_icon` |
| Title and second line | head of the screen | `phone.screen_texts` (labels `0C7108C0`, `8C61189D`) |
| Two rows | "Say hello", "Menu" | `phone.screen_texts`, `select` index 0 and 1 |
| Section with one row | "Options", "Sound: on" | `phone.screen_rows(name, 1)`, `select` index 3 |
| List page, up to 11 rows | row 1 opens it | `phone.screen_list`, `select` with `e.list = true` |
| Menus inside menus | Colors, Numbers, About › Deeper | a new `phone.screen_list` per page |
| Pick-one list | Colors, Numbers | the chosen row marked with `»` |
| Server round trip | "Ping the server" | `net.emit` and the answer in a row |

## Demo Photos (borrows the Gallery screen)

The tile opens the Gallery with the albums of this resource and nothing else:
titles, covers and photos from `pictures/*.b64` (three logos as 512×512 PNGs).
The game navigates as usual: album cards, the photo grid of an album, and the
full-screen viewer that pages with left and right.

| Part | API |
|---|---|
| Pictures in the game's store | `phone.picture(name, base64png)` |
| Its albums: title, cover, photos | `phone.screen_gallery(name, { { title, cover?, photos = { key, … } }, … })` |
| The head of an album | `phone.screen_texts(name, { ["82ee0db3"] = words })` |
| (any screen) one picture of the game's as one of ours | `phone.screen_picture(name, key, ours)`, only while the app is open |

Up to 3 albums. Choosing one of ours makes the game fill its largest album
(19 photos in free roam), so an album can have up to 19 photos; more are not
shown. The log says how many slots the game gave. The real Gallery stays as it
is.

## Limits

- An app shows a stock screen's layout. Its words, rows and icon are the
  script's, the arrangement and style are the game's.
- The main screen reads its words when it opens: a change shows the next time
  the app is opened. The list page changes while it is up.
- The list page has at most 11 rows, and its round marks belong to the layout.
- The game's font has no `●` or `○`; `‹ › »` work.
- Pictures are at most 512×512 and 16 per game; a square fills the Gallery's
  cards. The Gallery's titles (album names) are still the game's.
- Choices made on the phone are local. Anything that counts (money, items,
  rights) is decided by the server, as with any client event.
