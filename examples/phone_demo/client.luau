--!nonstrict
-- phone_demo: apps in the game's own phone, built from the phone's own parts
-- with FasterMP's phone API. No web page: every word, row and icon here is the
-- game's UI showing what this script gives it.
--
-- Two tiles:
--   "Demo"         borrows the Settings screen and fills all of it: a head
--                  (title and second line), two rows, a section with one
--                  more row, and the list page row 1 opens (up to 11 rows,
--                  menus inside menus, a pick-one list, a server round trip).
--   "Demo Photos"  borrows the Gallery screen: another app's parts (album
--                  cards, a photo grid, a full-screen viewer) showing pictures
--                  of this resource; the game navigates them as usual.
--
-- How a phone app is put together:
--   1. phone.app_add(name, words, icon?, screen?)  a tile; `screen` is the stock
--      app whose screen it opens (Settings "a4feb6f7", Gallery "1a7e17bc", …)
--   2. phone.picture / phone.app_icon              its own icon (a PNG as base64)
--   3. phone.capture(id)                           choices reach this script only
--   4. phone.screen_texts(name, {label = words})   the screen's words while it is up
--   5. phone.screen_rows(name, 0..2)               the Settings section's extra rows
--   6. phone.screen_list(name, {words, …})         the list page row 1 opens
--   7. phone.screen_gallery(name, albums)          a borrowed Gallery shows these
--                                                  albums and photos, nothing else
--      phone.screen_picture(name, key, ours)       (any screen) one of its pictures
--                                                  as one of ours while it is open
--   8. phone.events()                              focus, row, select, back (each
--                                                  with .app, .index and .list)
-- The main screen reads its words when it opens: changes show the next time
-- the app is opened. The list page changes while it is up.

local SETTINGS = "a4feb6f7"
local GALLERY = "1a7e17bc"
-- The pictures this resource brings (PNG as base64 in pictures/).
local PICTURES = { "sixm", "sixm-dark", "sixm-white" }
-- What "Demo Photos" shows: its albums, each with a title, a cover (default:
-- its first photo) and photos, by picture name. The Gallery's own albums and
-- photos are not shown. Up to 3 albums; the photos an album can have are the
-- slots the game's largest album gives (the log says how many).
local ALBUMS = {
    { title = "Logos", photos = { "sixm", "sixm-dark", "sixm-white" } },
    { title = "Dark", cover = "sixm-dark", photos = { "sixm-dark", "sixm-dark", "sixm" } },
    { title = "Just one", photos = { "sixm-white" } },
}
-- The head of an album ("Gallery"), a word of the screen like any other.
local GALLERY_TEXTS = { ["82ee0db3"] = "FasterMP Photos" }

-- The words of the Settings screen this app gives its own (label hashes).
local LABEL = {
    title = "0C7108C0", -- the head's big line ("Unknown" in free roam)
    subtitle = "8C61189D", -- the head's second line ("iFruit")
    row0 = "BF03BCA5", -- row 0: select index 0 ("Wallpaper")
    row1 = "26806143", -- row 1: index 1, opens the list page ("Ringtone")
    section = "4E692A09", -- the section's title: index 2, cannot be chosen
    extra = "22D8A919", -- the section's row: index 3
}

local demoId: string? = nil
local photosId: string? = nil

local state = {
    hellos = 0,
    sound = true,
    color = "Blue",
    number = 0,
    ping = "not yet",
}

local function notice(text: string)
    -- The game's own toast; a FasterMP notice where this build has none.
    local ok, shown = pcall(ui.game_notice, "toast", text)
    if not (ok and shown) then
        ui.notify(text, 3000)
    end
end

-- The main screen ------------------------------------------------------------

local function showMain()
    local ok, err = pcall(phone.screen_texts, "demo", {
        [LABEL.title] = "Phone Demo",
        [LABEL.subtitle] = string.format("Hellos %d · %s · %d", state.hellos, state.color, state.number),
        [LABEL.row0] = "Say hello",
        [LABEL.row1] = "Menu",
        [LABEL.section] = "Options",
        [LABEL.extra] = "Sound: " .. (if state.sound then "on" else "off"),
    })
    if not ok then
        print("phone_demo: texts not set: " .. tostring(err))
    end
end

-- What each main row does, by select index.
local MAIN = {
    [0] = function()
        state.hellos += 1
        notice(string.format("Hello #%d from phone_demo", state.hellos))
        showMain()
    end,
    -- Index 1 opens the list page: the game shows it, nothing to do here.
    [3] = function()
        state.sound = not state.sound
        notice("Sound " .. (if state.sound then "on" else "off") .. " (the row says so when the app opens again)")
        showMain()
    end,
}

-- The list page: a menu tree --------------------------------------------------
--
-- Each page is a list of rows { words, go = page } or { words, run = fn }.
-- The page has room for 11 rows; "‹ Back" goes up one level (the phone's own
-- back leaves the list page).

local pages = {}
local page = "root"
local shown: { any } = {}

local function showPage()
    shown = pages[page]()
    local words = {}
    for i, row in ipairs(shown) do
        words[i] = row[1]
    end
    local ok, err = pcall(phone.screen_list, "demo", words)
    if not ok then
        print("phone_demo: list not set: " .. tostring(err))
    end
end

local function go(to: string)
    page = to
    showPage()
end

local BACK = { "‹ Back", go = "root" }

pages.root = function()
    return {
        { "Colors ›", go = "colors" },
        { "Numbers ›", go = "numbers" },
        { "Ping the server", run = function()
            net.emit("phone_demo:ping")
            notice("Ping sent…")
        end },
        { "Server said: " .. state.ping },
        { "About ›", go = "about" },
    }
end

-- A pick-one list: the chosen row is marked in its words with "»" (the game's
-- font has no ● or ○). The page's round marks belong to the layout and stay
-- as the game draws them.
pages.colors = function()
    local rows = { BACK }
    for _, c in ipairs({ "Red", "Green", "Blue", "Yellow" }) do
        table.insert(rows, {
            (if c == state.color then "» " else "") .. c,
            run = function()
                state.color = c
                showPage()
                showMain()
            end,
        })
    end
    return rows
end

-- The most rows a page has: back and ten numbers.
pages.numbers = function()
    local rows = { BACK }
    for n = 1, 10 do
        table.insert(rows, {
            (if n == state.number then "» " else "") .. "Number " .. n,
            run = function()
                state.number = n
                notice("You chose " .. n)
                showPage()
                showMain()
            end,
        })
    end
    return rows
end

-- Rows without an action are plain text.
pages.about = function()
    return {
        BACK,
        { "A native app of the game phone" },
        { "Settings screen, borrowed" },
        { "Rows and list from Luau" },
        { "No web page, no NUI" },
        { "Deeper ›", go = "deeper" },
    }
end

pages.deeper = function()
    return {
        { "‹ Back", go = "about" },
        { "A menu three levels down" },
    }
end

local function choosePage(index: number)
    local row = shown[index + 1]
    if not row then
        return
    end
    if row.go then
        go(row.go)
    elseif row.run then
        row.run()
    end
end

-- Events ------------------------------------------------------------------------

local function poll()
    local ok, events = pcall(phone.events)
    if not ok or type(events) ~= "table" then
        return
    end
    for _, e in ipairs(events) do
        if e.app == demoId then
            if e.kind == "select" and e.list then
                choosePage(e.index)
            elseif e.kind == "select" and MAIN[e.index] then
                MAIN[e.index]()
            elseif e.kind == "back" and e.list then
                -- The phone's back left the list page: start at the top next time.
                go("root")
            end
        end
    end
end

net.on("phone_demo:pong", function(msg)
    if type(msg) == "table" and type(msg.time) == "string" and type(msg.players) == "number" then
        state.ping = string.format("%s, %d online", msg.time, msg.players)
        notice("Pong: " .. state.ping)
        if page == "root" then
            showPage()
        end
    end
end)
-- Setup -------------------------------------------------------------------------
-- A client call gets 100 ms. Decoding a picture takes a good part of that, so the
-- setup is a list of small steps and each tick runs only the next one: the tile
-- first, then the icon, then one picture a tick. Do the same in your own resource
-- whenever it loads more than one picture.

local todo: { () -> () } = {}
local keys: { [string]: string } = {}

local function finishGallery()
    local albums = {}
    for _, a in ipairs(ALBUMS) do
        local photos = {}
        for _, name in ipairs(a.photos) do
            if keys[name] then
                table.insert(photos, keys[name])
            end
        end
        table.insert(albums, { title = a.title, cover = a.cover and keys[a.cover], photos = photos })
    end
    local aok, aerr = pcall(phone.screen_gallery, "photos", albums)
    if not aok then
        print("phone_demo: gallery not set: " .. tostring(aerr))
    end
    local tok, terr = pcall(phone.screen_texts, "photos", GALLERY_TEXTS)
    if not tok then
        print("phone_demo: gallery texts not set: " .. tostring(terr))
    end
    print("phone_demo: tiles Demo and Demo Photos are on the phone's home screen")
end

local function addPhotos()
    local gok, gid = pcall(phone.app_add, "photos", "Demo Photos", nil, GALLERY)
    if not gok then
        print("phone_demo: no photos tile: " .. tostring(gid))
        return
    end
    photosId = gid
    -- Not captured: the game opens albums and photos as it always does.
    -- Our albums and photos in place of the Gallery's own, one picture a tick.
    for _, name in ipairs(PICTURES) do
        table.insert(todo, function()
            local b64 = files.read("pictures/" .. name .. ".b64")
            local pok, key = false, "not in the bundle"
            if b64 then
                pok, key = pcall(phone.picture, name, b64)
            end
            if pok then
                keys[name] = key
            else
                print("phone_demo: picture " .. name .. " not loaded: " .. tostring(key))
            end
        end)
    end
    table.insert(todo, finishGallery)
end

local function addIcon()
    local data = files.read("icon.b64")
    if data then
        local pok, key = pcall(phone.picture, "icon", data)
        if pok then
            pcall(phone.app_icon, "demo", key)
        else
            print("phone_demo: own icon not loaded: " .. tostring(key))
        end
    end
end

local function addDemo()
    if not phone.available() then
        print("phone_demo: this FasterMP build does not follow the game phone")
        return
    end
    local ok, id = pcall(phone.app_add, "demo", "Demo", nil, SETTINGS)
    if not ok then
        print("phone_demo: no tile: " .. tostring(id))
        return
    end
    demoId = id
    phone.capture(id)
    pcall(phone.screen_rows, "demo", 1)
    showMain()
    showPage()
    table.insert(todo, addIcon)
    table.insert(todo, addPhotos)
end

todo = { addDemo }
on("tick", function()
    local step = table.remove(todo, 1)
    if step then
        step()
        return
    end
    if demoId then
        poll()
    end
end)
