local function action(id: string, key: string, pad: string?): boolean
    if type(input.action_pressed) == "function" then return input.action_pressed(id) end
    return input.pressed(key) or (pad ~= nil and type(input.pad_pressed) == "function" and input.pad_pressed(pad))
end

--!strict
-- The main menu: vehicles, characters, pages of other resources, players and
-- settings. F3 (or /ped) opens it; Up/Down choose, Enter picks,
-- Backspace goes back, Page Up/Down jump, F3 or Esc closes. /ped reset makes
-- you yourself again.

local COLUMNS = 44
local PAGE = 12
local WEB_PAGE = 20 -- rows in the browser menu, which is slimmer
local ROOT = "FasterMP menu"

-- side: short text at the end of the row; opens: it leads to another list.
-- key: what a row of the main list is, wherever it stands.
type Item = { label: string, side: string?, opens: boolean?, key: string?, go: (() -> ())? }
-- at: the chosen row; 0: none, its row is gone, so a press meant for it starts
-- nothing. id: another one whenever another list, or part of one, is shown.
type Screen = { title: string, items: { Item }, at: number, id: number }

local stack: { Screen } = {} -- the screens open, the last one shown; empty: closed
local open = false
local web = false
local menu = nil
local page = { title = ROOT, items = {{id="empty",label="No entries",kind="button",disabled=true,onSelect=function() end}} }

local show: (boolean) -> ()
local draw: () -> ()

local added = nil
local screens = 0
local function fresh(): number
	screens += 1
	return screens
end
local function enter(title: string, items: { Item })
	table.insert(stack, { title = title, items = items, at = 1, id = fresh() })
	draw()
end

-- The lines of a file as categories, in the file's order.
local cars = {}
local function read(file: string, pick: (string, string) -> (), index): { Item }
	local order: { string } = {}
	local lists: { [string]: { Item } } = {}
	for line in string.gmatch(files.read(file) or "", "[^\r\n]+") do
		local cat, name, model = string.match(line, "^([^#|][^|]*)|([^|]+)|(%x+)$")
		if cat and name and model then
			if not lists[cat] then
				lists[cat] = {}
				table.insert(order, cat)
			end
			table.insert(lists[cat], {
				label = name,
				go = function()
					pick(name, model)
				end,
			})
            if index and not index[model] then
                index[model] = {model=model, name=name, go=lists[cat][#lists[cat]].go}
            end
		end
	end
	local out: { Item } = {}
	for _, cat in order do
		table.insert(out, {
			label = cat,
			side = tostring(#lists[cat]),
			opens = true,
			go = function()
				enter(cat, lists[cat])
			end,
		})
	end
	return out
end

-- The first n letters, never half of one.
local function letters(text: string, n: number): string
    local stop = utf8.offset(text, n + 1)
    return if stop then text:sub(1, stop - 1) else text
end
-- As much as fits in n bytes, never half a letter.
local function fit(text: string, n: number): string
    while #text > n do text = text:sub(1, (utf8.offset(text, -1) or #text) - 1) end
    return text
end

-- Bookmarks of this session.
local function remember(list, model)
    local old = table.find(list, model)
    if old then table.remove(list, old) end
    table.insert(list, 1, model)
    if #list > 8 then table.remove(list) end
end
-- Rows to find something by name, and what was pinned or used before. `use` is
-- what its own row says; `home` opens the list these rows are in again.
local function finder(index, pins, recent, use, home)
    local function inspect(record)
        local pinned = table.find(pins, record.model)
        enter(record.name, {
            {label=use, go=record.go},
            {label=if pinned then "Unpin" else "Pin for this session", go=function()
                if pinned then table.remove(pins, pinned) else remember(pins, record.model) end
                stack = {stack[1]}
                home()
            end},
        })
    end
    local function rows(ids)
        local out = {}
        for _, id in ids do
            local record = index[id]
            if record then
                table.insert(out, {label=record.name, opens=true, go=function() inspect(record) end})
            end
        end
        return out
    end
    local function narrow(ids, prefix, depth)
        local title = if prefix == "" then "Find by name" else "Find: " .. prefix
        if #ids <= PAGE or depth > 24 then enter(title, rows(ids)); return end
        local groups, keys, options = {}, {}, {}
        for _, id in ids do
            local key = letters(index[id].name:lower(), depth)
            if not groups[key] then groups[key] = {}; table.insert(keys, key) end
            table.insert(groups[key], id)
        end
        table.sort(keys)
        for _, key in keys do
            table.insert(options, {label=key, side=tostring(#groups[key]), opens=true, go=function()
                if key == prefix then enter("Find: " .. key, rows(groups[key]))
                else narrow(groups[key], key, depth + 1) end
            end})
        end
        enter(title, options)
    end
    local find = {label="Find by name", opens=true, go=function()
        local all = {}
        for id in index do table.insert(all, id) end
        table.sort(all, function(a,b) return index[a].name:lower() < index[b].name:lower() end)
        narrow(all, "", 1)
    end}
    local before = {}
    for _, list in {{"Pinned", pins}, {"Used before", recent}} do
        local title, ids = list[1], list[2]
        if #ids > 0 then
            table.insert(before, {label=title, side=tostring(#ids), opens=true, go=function() enter(title, rows(ids)) end})
        end
    end
    return find, before
end

local carPins, carRequests = {}, {}
-- The server's car resource makes it: one each, everyone sees it.
local vehicles = read("vehicles.txt", function(name, model)
    remember(carRequests, model)
	execute("car " .. model)
	ui.notify("Requested " .. name, 3000)
	show(false)
end, cars)

local looks, lookPins, lookRequests = {}, {}, {}
local characters = read("peds.txt", function(name, model)
    remember(lookRequests, model)
	skin.set(model)
	ui.notify("Becoming " .. name, 3000)
end, looks)

-- What the server lets this menu show (server.luau). It shows; it allows nothing.
local allowed = {}
-- One row that acts right away stands in both lists at a place that does not
-- move while the list is open.
local function submenu(title, act, list, index, pins, recent, use, home)
    local items, before = {}, {}
    if next(index) and allowed[home] then
        local find
        find, before = finder(index, pins, recent, use, function() submenu(title, act, list, index, pins, recent, use, home) end)
        table.insert(items, find)
    end
    table.insert(items, act)
    for _, rows in {before, list} do
        for _, row in rows do table.insert(items, row) end
    end
    enter(title, items)
end
local function vehicleMenu()
    submenu("Vehicles", {label="Remove my vehicle", go=function() execute("dv"); show(false) end},
        vehicles, cars, carPins, carRequests, "Bring it here", "cars")
end
local function characterMenu()
    submenu("Characters", {label="Be yourself again", go=function() skin.reset(); show(false) end},
        characters, looks, lookPins, lookRequests, "Become this character", "looks")
end

-- Snapshot of the existing client view; no polling, location transfer,
-- per-peer ping guesses or mutations. Avoid splitting a UTF-8 name.
local function roster()
    local session = if type(roster_session) == "function" then roster_session() else {}
    local title = if session.latency then "Players | my ping: " .. session.latency .. " ms" else "Players"
    local people = players()
    table.sort(people, function(a,b) return a.id < b.id end)
    local items = {{label="Refresh", go=function() table.remove(stack); roster() end}}
    for _, p in people do
        local name = p.name:gsub("%c", " ")
        table.insert(items, {label=letters("#" .. p.id .. " " .. name, COLUMNS - 2)})
    end
    enter(title, items)
end

local serial, waiting, deadline = 0, nil, 0
-- The newest ticket answered: an answer is kept even once its menu closed.
local heard = 0
local large = false
-- The page directory is a snapshot. Selection sends only a stable row id
-- back to the VM that published it, never a command from a label.
local epoch, admin = -1, false
local function pageItems(p)
    local entries = {}
    for _, row in ipairs(p.rows) do
        if not row.admin or admin then
            local side = {}
            if row.number then table.insert(side, tostring(row.number)) end
            if row.state ~= nil then table.insert(side, if row.state then "On" else "Off") end
            table.insert(entries, {label=row.label, side=if #side > 0 then table.concat(side, " ") else nil, go=function()
                show(false)
                if not ui.page(p.owner, p.rev, row.id) then ui.notify("Page changed. Open F3 again.", 2400) end
            end})
        end
    end
    if #entries > PAGE then
        local function find(list, depth)
            if #list <= PAGE or depth > 24 then enter(p.title, list); return end
            local groups, keys, options = {}, {}, {}
            for _, entry in ipairs(list) do
                local key = letters(entry.label:lower(), depth)
                if not groups[key] then groups[key] = {}; table.insert(keys, key) end
                table.insert(groups[key], entry)
            end
            table.sort(keys)
            for _, key in ipairs(keys) do
                table.insert(options, {label=key, side=tostring(#groups[key]), opens=true, go=function() find(groups[key], depth+1) end})
            end
            enter(p.title, options)
        end
        local all = table.clone(entries)
        table.insert(entries, 1, {label="Find by name", opens=true, go=function() find(all, 1) end})
    end
    return entries
end

-- The main list. It changes while it is open: the server's answer, pages that
-- come and go. The chosen row stays the chosen one by its key, and each key has
-- one id for the browser as long as the menu is open.
local rowIds, rowCount = {}, 0
local rebuild: () -> ()
function rebuild()
    local pages = {}
    if type(ui.page) == "function" then
        epoch = ui.page("epoch")
        pages = ui.page("list")
        table.sort(pages, function(a,b)
            local x,y = a.title:lower(),b.title:lower()
            if x == y then return a.owner < b.owner end
            return x < y
        end)
    end
    local root = stack[1]
    local chosen = root.items[root.at]
    local items = {
        {key="vehicles", label="Vehicles", opens=true, go=vehicleMenu},
        {key="characters", label="Characters", opens=true, go=characterMenu},
    }
    local stillHere = false
    for _, p in ipairs(pages) do
        local entries = pageItems(p)
        if #entries > 0 then
            if added == p.rev then stillHere = true end
            table.insert(items, {key="page:" .. p.owner, label=p.title, opens=true, go=function()
                added = p.rev
                enter(p.title, entries)
            end})
        end
    end
    local function tool(key, row)
        row.key = "tool:" .. key
        if allowed[key] then table.insert(items, row) end
    end
    if type(players) == "function" then tool("players", {label="Players nearby", opens=true, go=roster}) end
    tool("settings", {label="FasterMP settings", go=function() show(false); execute("settings") end})
    tool("controls", {label="Controls", go=function() show(false); execute("rebinds") end})
    if web then tool("scale", {label="Larger text", side=if large then "On" else "Off", go=function() large = not large; rebuild(); draw() end}) end
    root.items = items
    if chosen then root.at = 0 end
    for i, row in items do
        if not rowIds[row.key] then rowCount += 1; rowIds[row.key] = rowCount end
        if chosen and row.key == chosen.key then root.at = i end
    end
    if added and not stillHere and #stack > 1 then stack = {root}; root.at = 0 end
    if #stack == 1 then added = nil end
end

net.on("peds:pages", function(ticket, allow)
    local n = tonumber(ticket)
    if not n or n > serial or n <= heard or type(allow) ~= "table" then return end
    heard = n
    -- Kept for the next opening too: the server answers at most every half
    -- second, so F3 pressed fast opened menus that never heard which pages
    -- this player has (and showed only everyone's).
    for _, key in {"looks", "players", "cars", "settings", "controls", "scale"} do
        allowed[key] = allow[key] == true
    end
    admin = allow.admin == true
    if not open or waiting ~= ticket then return end
    waiting = nil
    if now() >= deadline then return end
    rebuild()
    if #stack == 1 then
        draw()
        if web and not menu.refresh() then show(false) end
    end
end)

local function browser_rows()
    local current = stack[#stack]
    local first = math.floor((math.max(current.at, 1) - 1) / WEB_PAGE) * WEB_PAGE + 1
    local last = math.min(first + WEB_PAGE - 1, #current.items)
    local out = {}
    local function item(id, row, run)
        table.insert(out, { id=id, label=fit(row.label, 96), kind="button", onSelect=run, actionLabel=row.side, opens=row.opens })
    end
    local function id(i)
        local row = current.items[i]
        return "entry-" .. (if row and row.key then rowIds[row.key] else i)
    end
    local function turn(to) current.at = to; current.id = fresh(); draw(); return true end
    for i = first, last do
        local selected = current.items[i]
        if not selected.go then
            table.insert(out, {id=id(i), label=selected.label, kind="info"})
            continue
        end
        item(id(i), selected, function()
            current.at = i
            if selected.go then selected.go() end
            return true
        end)
    end
    if first > 1 then item("prev", {label="Previous page"}, function() return turn(first - 1) end) end
    if last < #current.items then item("next", {label="Next page"}, function() return turn(last + 1) end) end
    if #out == 0 then item("empty", {label="No entries"}, function() return false, "No entries are available." end) end
    page.cursor = if current.at == 0 then "none" else id(current.at)
    page.screen = current.id
    page.large = large
    page.title = current.title
    -- The way back is the arrow beside the title, B or Esc.
    page.canBack = #stack > 1
    page.description = if #current.items > WEB_PAGE then string.format("%d-%d of %d", first, last, #current.items) else nil
    page.items = out
end

if type(SixMModMenu) == "table" then
    menu = SixMModMenu.new({
        title = "FasterMP",
        closeKey = function() return type(input.action_key) == "function" and input.action_key("spawn") or "F3" end,
        pages = { main = page },
        onClose = function() waiting = nil; web = false; open = false; input.capture(false); ui.hide("left") end,
        onBack = function()
            if #stack <= 1 then return false end
            table.remove(stack); if #stack == 1 then added = nil end; draw(); return true
        end,
    })
end

function draw()
    if web and menu then
        browser_rows()
        return
    end
	local s = stack[#stack]
	local rows: { any } = { { band = "title", spans = { { 1, s.title, "heading" } } } }
	local first = math.floor((math.max(s.at, 1) - 1) / PAGE) * PAGE + 1
	for i = first, math.min(first + PAGE - 1, #s.items) do
		local side = if s.items[i].side then "  " .. s.items[i].side else ""
		table.insert(rows, {
			band = if i == s.at then "selected" else "plain",
			spans = { { 1, letters(s.items[i].label, COLUMNS - 2 - #side) .. side, "text" } },
		})
	end
	table.insert(rows, { band = "rule", spans = {} })
	table.insert(rows, { band = "plain", spans = { { 1, s.at .. "/" .. #s.items .. "  Enter pick  Bksp back  F3 close", "dim" } } })
	ui.show("left", COLUMNS, rows)
end

function show(on: boolean)
    open = on
    if not on then
        waiting = nil
        if web and menu then menu.close() end
        web = false
        input.capture(false)
        ui.hide("left")
        return
    end
    if on then
        stack = {{title=ROOT, items={}, at=1, id=fresh()}}
        -- The pages last heard of until the server answers again.
        added = nil
        rowIds, rowCount = {}, 0
        rebuild()
        serial = serial % 999999999 + 1
        local ticket = tostring(serial)
        waiting = ticket
        deadline = now() + 3.5
        net.emit("peds:open", ticket)
        set_timeout(3500, function()
            if waiting == ticket then waiting = nil end
        end)
        if menu and type(IsNuiReady) == "function" and IsNuiReady() then
            browser_rows()
            web = menu.open()
            if web then input.capture(false); ui.hide("left"); return end
            open = true
            waiting = ticket
        end
        input.capture(true)
        draw()
    end
end

local function move(to: number)
	local s = stack[#stack]
	s.at = math.clamp(to, 1, #s.items)
	draw()
end

on("tick", function()
    if web and type(IsNuiFocused) == "function" and not IsNuiFocused() then return show(false) end
    if not web and action("spawn","f3","lb+left") then return show(not open) end
    if not open then return end
    if not web and input.pressed("escape") then return show(false) end
    if type(ui.page) == "function" then
        if #stack == 1 then added = nil end
        if epoch ~= ui.page("epoch") then
            rebuild()
            if #stack == 1 then draw(); if web and not menu.refresh() then show(false) end end
        end
    end
    if web or not open then return end
	local s = stack[#stack]
	local n = #s.items
	if input.pressed("backspace") or action("back","escape","b") then
		if #stack > 1 then
			table.remove(stack)
			draw()
		else
			show(false)
		end
	elseif action("accept","enter","a") then
		local row = s.items[s.at]
		if row and row.go then
			row.go()
		end
	elseif action("up","up","up") then
		move(if s.at == 0 then n else (s.at - 2) % n + 1)
	elseif action("down","down","down") then
		move(s.at % n + 1)
	elseif action("page_up","pageup") then
		move(s.at - PAGE)
	elseif action("page_down","pagedown") then
		move(s.at + PAGE)
	end
end)

register_command("ped", function(_, args)
	if args[1] == "reset" then
		skin.reset()
	elseif args[1] == "open" then
		-- Opened from elsewhere (the chat box's F3): open, never closed.
		if not open then show(true) end
	else
		show(not open)
	end
end, { help = "vehicles and peds (F3); /ped reset", usage = "/ped [reset]",
	details = { "nothing: opens or closes the menu of vehicles and peds (F3)", "reset: be yourself again" }, complete = { { "reset" } } })

on("resource_stopping", function() show(false) end)
