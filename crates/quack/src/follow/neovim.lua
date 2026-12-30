-- Everything quack asks of Neovim. quack sends this file with each question, so a Neovim that
-- was started again needs nothing set up, and the file leaves no global function behind.
--
-- `QuackPiece` is the highlight of the piece on screen. quack defines it while it is undefined
-- or still as quack last left it, which `vim.g.quack_highlight` records; a `QuackPiece` you
-- define yourself is kept. `QuackAdded`, `QuackModified` and `QuackRemoved` colour the lines a
-- change touched and link to the diff groups until you define them. `vim.g.quack_piece` holds
-- the file, first line, last line and title of the piece, for a statusline of yours.

local ask = ...
local api, fn = vim.api, vim.fn

local PIECE = api.nvim_create_namespace('quack-piece')
local CHANGE = api.nvim_create_namespace('quack-change')

-- How far the derived highlight lies from the Normal background toward its foreground.
local SHADE = 0.15

local function ordinary(win)
  return api.nvim_win_get_config(win).relative == ''
    and vim.bo[api.nvim_win_get_buf(win)].buftype == ''
end

-- The window the owner reads code in, and whether it is the current one: the current window
-- when it shows a file, else the one they were in before it, else another on the tab page. A
-- terminal, a file tree or a floating window is never taken, so quack run in a terminal inside
-- Neovim shows the code beside itself.
local function reading()
  local current = api.nvim_get_current_win()
  if ordinary(current) then
    return current, true
  end
  local before = fn.win_getid(fn.winnr('#'))
  if before ~= 0 and before ~= current and ordinary(before) then
    return before, false
  end
  for _, win in ipairs(api.nvim_tabpage_list_wins(0)) do
    if ordinary(win) then
      return win, false
    end
  end
  return nil, false
end

-- The buffer of `file`: the one there is, as it is, or a new one loaded without questions.
local function buffer(file)
  if fn.filereadable(file) == 0 then
    error(file .. ' cannot be read', 0)
  end
  local buf = fn.bufadd(file)
  if not api.nvim_buf_is_loaded(buf) then
    fn.bufload(buf)
    vim.bo[buf].buflisted = true
  end
  return buf
end

-- Shows `buf` at `line` in the reading window, or in a new window left of the current one when
-- no window can be read in. The current window stays current.
local function place(buf, line)
  local win = reading()
  if not win then
    win = api.nvim_open_win(buf, false, { split = 'left' })
  elseif api.nvim_win_get_buf(win) ~= buf then
    api.nvim_win_set_buf(win, buf)
  end
  api.nvim_win_set_cursor(win, { math.min(line, api.nvim_buf_line_count(buf)), 0 })
  return win
end

local function wipe(namespace)
  for _, buf in ipairs(api.nvim_list_bufs()) do
    api.nvim_buf_clear_namespace(buf, namespace, 0, -1)
  end
end

local function channels(colour)
  return math.floor(colour / 65536), math.floor(colour / 256) % 256, colour % 256
end

-- The Normal background moved SHADE of the way toward its foreground; nil when the theme
-- leaves either to the terminal.
local function blend()
  local normal = api.nvim_get_hl(0, { name = 'Normal', link = false })
  if not (normal.bg and normal.fg) then
    return nil
  end
  local back, fore = { channels(normal.bg) }, { channels(normal.fg) }
  local mixed = {}
  for n = 1, 3 do
    mixed[n] = math.floor(back[n] * (1 - SHADE) + fore[n] * SHADE + 0.5)
  end
  return ('#%02x%02x%02x'):format(mixed[1], mixed[2], mixed[3])
end

-- Defines QuackPiece for `highlight` while it is quack's to define, and says what came of it:
-- 'owners' when the owner defined it, 'unknown' when `highlight` names a colour Neovim does not
-- know, else 'set'.
local function paint(highlight)
  local now = api.nvim_get_hl(0, { name = 'QuackPiece' })
  if next(now) ~= nil and not vim.deep_equal(now, vim.g.quack_highlight) then
    return 'owners'
  end
  local known = highlight.colour == nil or api.nvim_get_color_by_name(highlight.colour) ~= -1
  local spec
  if highlight.group then
    spec = { link = highlight.group }
  elseif highlight.colour and known then
    spec = { bg = highlight.colour, ctermbg = highlight.cterm }
  else
    local shade = vim.o.termguicolors and blend()
    spec = shade and { bg = shade } or { link = 'CursorLine' }
  end
  api.nvim_set_hl(0, 'QuackPiece', spec)
  vim.g.quack_highlight = api.nvim_get_hl(0, { name = 'QuackPiece' })
  return known and 'set' or 'unknown'
end

for group, diff in pairs({ Added = 'DiffAdd', Modified = 'DiffChange', Removed = 'DiffDelete' }) do
  api.nvim_set_hl(0, 'Quack' .. group, { link = diff, default = true })
end

local function unshow()
  wipe(PIECE)
  vim.g.quack_piece = nil
end

-- Marks `hunks` in `file`, each { kind, first, added, rest, lines }, in place of the marks
-- before. `kind` is 'made' for a whole new file, 'added', 'modified', or 'gone' when only lines
-- were removed. `added` lines start at line `first`; `lines`, and `rest` more, were removed
-- before it and are drawn there as lines that are not in the buffer.
local function mark(file, hunks)
  wipe(CHANGE)
  if #hunks == 0 then
    return
  end
  local buf = buffer(file)
  local count = api.nvim_buf_line_count(buf)
  local tab = (' '):rep(vim.bo[buf].tabstop)
  for _, hunk in ipairs(hunks) do
    local old = {}
    for _, line in ipairs(hunk.lines) do
      old[#old + 1] = { { '- ' .. line:gsub('\t', tab), 'QuackRemoved' } }
    end
    if #old > 0 and hunk.rest > 0 then
      old[#old + 1] = { { ('- … %d more removed lines'):format(hunk.rest), 'QuackRemoved' } }
    end
    local past = hunk.first > count
    local row = math.min(hunk.first, count) - 1
    local drawn = { virt_lines = #old > 0 and old or nil, virt_lines_above = not past, priority = 100 }
    if hunk.kind == 'gone' then
      if #old == 0 then
        drawn.sign_text = past and '_' or '‾'
        drawn.sign_hl_group = 'Removed'
      end
      api.nvim_buf_set_extmark(buf, CHANGE, row, 0, drawn)
    else
      local modified = hunk.kind == 'modified'
      drawn.sign_text = modified and '~' or '+'
      drawn.sign_hl_group = modified and 'Changed' or 'Added'
      drawn.line_hl_group = ({ added = 'QuackAdded', modified = 'QuackModified' })[hunk.kind]
      local last = math.min(hunk.first + hunk.added - 1, count)
      for line = hunk.first, last do
        api.nvim_buf_set_extmark(buf, CHANGE, line - 1, 0, drawn)
        drawn.virt_lines = nil
      end
    end
  end
end

local asked = {}

-- Shows lines `first` to `last` of `file` in the reading window, highlighted, near its top
-- third, with the changes of `hunks` marked.
function asked.show(a)
  local buf = buffer(a.file)
  local win = place(buf, a.first)
  unshow()
  local last = math.min(a.last, api.nvim_buf_line_count(buf))
  for line = a.first, last do
    api.nvim_buf_set_extmark(buf, PIECE, line - 1, 0, { line_hl_group = 'QuackPiece', priority = 200 })
  end
  vim.g.quack_piece = { file = a.file, first = a.first, last = a.last, title = a.title }
  local height = api.nvim_win_get_height(win)
  local above = math.max(0, math.min(math.floor(height / 3), height - (a.last - a.first) - 2))
  api.nvim_win_call(win, function()
    fn.winrestview({ topline = math.max(1, a.first - above) })
  end)
  mark(a.file, a.hunks)
  return {}
end

function asked.mark(a)
  mark(a.file, a.hunks)
  return {}
end

function asked.clear()
  unshow()
  wipe(CHANGE)
  return {}
end

-- Shows `file` at `line` in the reading window and makes that window the current one.
function asked.visit(a)
  api.nvim_set_current_win(place(buffer(a.file), a.line))
  return {}
end

local function file(buf)
  local name = api.nvim_buf_get_name(buf)
  return vim.bo[buf].buftype == '' and name ~= '' and name or nil
end

-- The lines selected in the reading window, else the cursor's line. Where that window is not
-- the current one nothing can be selected in it now, so the last selection made there counts
-- while the cursor is still in it.
function asked.selection()
  local win, current = reading()
  local name = win and file(api.nvim_win_get_buf(win))
  if not name then
    return {}
  end
  local at = api.nvim_win_get_cursor(win)[1]
  local first, last = at, at
  if current then
    local mode = fn.mode()
    if mode == 'v' or mode == 'V' or mode == '\22' then
      first, last = math.min(at, fn.line('v')), math.max(at, fn.line('v'))
    end
  else
    local buf = api.nvim_win_get_buf(win)
    local from, to = api.nvim_buf_get_mark(buf, '<')[1], api.nvim_buf_get_mark(buf, '>')[1]
    if from > 0 and from <= at and at <= to then
      first, last = from, to
    end
  end
  return { file = name, first = first, last = last }
end

-- The word under the cursor of the reading window, with its line.
function asked.point()
  local win = reading()
  local name = win and file(api.nvim_win_get_buf(win))
  if not name then
    return {}
  end
  local word = api.nvim_win_call(win, function()
    return fn.expand('<cword>')
  end)
  if word == '' then
    return {}
  end
  return { file = name, line = api.nvim_win_get_cursor(win)[1], name = word }
end

function asked.probe()
  return {}
end

local ok, answer = pcall(function()
  if ask.seen and #api.nvim_list_uis() == 0 then
    error('no one is looking at this Neovim', 0)
  end
  local painted = paint(ask.highlight)
  local answer = asked[ask.what](ask)
  answer.paint = painted
  return answer
end)
return vim.json.encode(ok and answer or { fault = tostring(answer) })
