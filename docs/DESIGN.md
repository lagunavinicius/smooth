# How Smooth works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through. It is as deep as the bar, and
  covers the screen only while something is open or moving, so that programs that let you pick a window find yours;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

The input window is only as large as what is in its region, because live wallpapers take one that covers the screen for a program in full screen.
So every island that stands by itself, the music among them, has a small one of its own (`win::second`), which is hidden while the island is not
there. Nothing between two islands takes clicks. What happens to these windows is reported for the first, which also keeps the keyboard, so nothing
else has to know that there are several.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without its window changing size on the
way: it has the whole screen before the first frame and until the last. With *Floating panels* enabled, the same pair draws the panel
separately and leaves the islands in place.
Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`). Nothing is painted behind them, as it would show
at their edges. They hang in a tree of DirectComposition, which cuts round corners in whole pixels unless it is told `BORDER_MODE_SOFT`.
If there is no picture of a window, the icon of its app stands there (`Likeness` in `core/tasks.rs`), and Windows is not asked again
while the preview is open. Of a minimised window that was never open Windows makes one up, an icon on a grey ground. That counts as none.
From one app to the next they fade, in the compositor like everything else: no timer runs for it.

What differs between screens is in `bar.screens`, by the path of the device (`util::monitor_names`), because the names and numbers of Windows
change with a restart. Only the difference is kept, so whatever is set for all of them still reaches every screen. A screen
on its own follows the settings for all, and when none of those connected should have a bar, the main one has it.
Whoever asks how the bar of a screen is, asks `State::bar_on`: that is the bar without the islands left out there, so how high the strip is, whether
summaries lie low and whom a window can push aside follow from it. How an island hides is the same on all screens.

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency). Before version 2004 of
Windows 10 there is no *live*, and the wallpaper stands in. From there to Windows 11 it needs a call without documentation
(`util::see_behind`).

While power is saved (`State::saving`, by default while Windows saves energy), the wallpaper takes the place of live glass, the springs are
the calm ones, and nothing moves without end: no sound wave, no title that scrolls by. Windows says when that begins and ends; nobody asks it.

In a contrast theme (`State::contrast`) every colour is one of the theme, the glass is solid and has no shadow, and `Palette::edge` is set:
`Ui::plate` and `Ui::chosen` draw an outline then, where a faint fill would not be seen.

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`). And Windows blurs live glass together with what lies around it, but only as far
as there is glass in the window: whatever opens above the bar would make all of it brighter or darker. So one point of glass lies there at all times
(`Overlay::feel`).

A style for the night (`look.motif`, `core/motif.rs`) is a choice that makes others: the dark theme, an accent, corners and a typeface, all of which can be
changed afterwards. What they were before is kept in `look.before`, as long as a style is on and no longer, and *Off* puts it back; going from one style to the next
leaves it alone. Besides, it has colours for dark glass (`Palette::on_glass`) and shapes of its own (`views/wings.rs`): a bat for the mark on the start button, for
the knob on the line of a song and in the corner of a notification, if no word or button is there. Its own accent is used as it is, as it was chosen for that glass;
any other is made readable on it. Light glass stays as it always is. In a contrast theme there are neither the colours nor the shapes (`State::motif`),
and the row is not in the settings.

What hangs on the edge of the screen is no glass (`Glass::join`, `compose/seam.rs`): one colour, a line of one unit along its outline, no tint and no shadow.
It widens in a soft curve where it meets the edge and is round on the other side. A mark, an island and a panel are the same shape in
different sizes: `compose/notch.rs` works the curves out from the height, once as expressions for the compositor and once in Rust for tests and
`--render`. There is one formula for all four edges, in what is along the edge and what goes away from it, and `notch::Way` turns that into x and y. One sheet reaches from the tip of one soft end to that of the other, and four clips, one in the other, cut the corners out of it. They
are paths of one unit that expressions scale and move. Their edges and the line are smoothed (`CompositionBorderMode::Soft`). In a window every
visual of a `Compositor` is like that without being told, all other glass and what lies in it too, so nothing there may ask for `Hard`. A picture
taken of visuals that are in no window is cut in whole pixels all the same, so how smooth something is can only be judged in a window. The cut on
a shared side lies between two pixels, so the two pieces show no gap at rest. The line follows the shape and is open along the edge of the
screen. There are two of these (`Solid`):

What stands upright at the side of the screen by itself is a solid piece too, in the colour of the mark: so the mark grows into the island and back,
as it does with the music. It cannot be glass. The live backdrop does not come through clips that lie in each other and have soft edges, and without them
the soft ends are jagged. One that is told to float (*Capsule*) is ordinary glass.

- *Black* is the island of the music, which is made to look like a part of the frame of the screen, in both themes. Its line is white, 40 % for the mark and
  22 % for all that is higher, or it would be lost on a dark wallpaper. What is painted on it uses the dark colours (`views::palette`).
- A *mark* is what is left of an island: a nearly solid fill and a line against it (`Palette::mark`). Plain glass that thin cannot be seen where the
  theme and the wallpaper look alike. Glass that floats turns into the same below 7 units of height and begins to do so at 18.

With a style, what is black has a hem on its far side (`compose/hem.rs`): one list of points for each cut, which the compositor and `--render` both draw. How deep it
is follows from the height of the glass by an expression, so it grows and goes with the springs: none up to 60 units of height, all of it from 130 on, and
28 units at the most. A mark has a small one in the accent. It lies below the glass and fills up its round corners, and the line of the glass ends where its own
begins. It is no part of the input region, so a click on it belongs to the program below. Upright pieces and those in the glass of the bar have none.

Two pieces that touch are one: on a side that is *shared* (`Sides`, `layout::shared`) there is no end, no line and no shadow. That moves with the same spring as the glass.

Glass that floats cannot come to hang on the edge, so what can be small (`Glass::shrink`) has its mark beside it, and one takes the place of the other
(`Glass::mark`). On its way out the glass sets out from the place and the size of the mark, which fades meanwhile. On its way back
it is the mark that sets out from the place of the glass, with its speed, but reaches down to the edge (`Hangs`). It takes over while the glass is still
12 units higher and 5 further than it will be, and goes on to its place; later than that, the glass would be a loose line beside the edge first. When
that will be is known from the springs, so the compositor gets all of the way at once and no timer waits for it. `motion::Fade` has the rules: 80 ms, never both
whole, never little of both, and turned round at any moment it goes on from where it is. Without animations one simply follows the other.

Windows draws a live backdrop again only where something in front of it changes. After a panel has closed, the islands could stay grey until the
pointer passed over them, so they get a veil too faint to see for a moment (`Glass::freshen`).

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

A folder in Start has its own sheet. It grows from the icon's position in the scrolled grid with the panel spring and
returns to it with the retreat spring. The sheet stops taking clicks as soon as it starts to close. Reopening the same
folder during that movement reuses the sheet and reverses the springs and fades.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

Three things move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is. Before it leaves, the bar lifts a little, most where the pointer was. That is
  only the speed it sets out with, so it is gone as soon as without.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click
  and hops.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

If Windows is set to show no animations, or `look.animations` says so, values jump and only short fades remain.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them. Long lists are
painted in strips, only near what is visible.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps.
A program with no icon in its file is asked for the one its window shows, and so is a shortcut to one.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages. What the user keeps is written by
one thread, in order (`Writer` in `core/store.rs`), and the program waits for it only at its end.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.

The key above Tab is known by its place, because what it types depends on the keyboard. With Alt it goes through the windows of the app in
front, but only when that is switched on: Japanese input methods and some editors use this shortcut.

Windows opens its own Start when Win is released and no other key came in between, so a key without a meaning is slipped in. While some games
run, even minimised, Windows takes no keys from other programs. That is tried out when Win goes down in a game, and outside of one once Windows
has refused a key, until it takes one again. Not at every press: other programs see that key too, and Telegram lost the next letter over it. If it
fails, Windows never hears that Win is down, and what it would have done with Win+E and the like is done by the shell (`Key::Native`). In a game only
Win on its own and Alt+Tab are taken, everything else stays with Windows. A Store app in full screen, or a small one kept on top, gives way to nobody but Windows,
so there Alt+Tab is left to it, too.

The hook hears nothing at all while a program that runs as administrator is in front, and some games have the same effect. There Windows opens its own
Start, whatever we do. But it also tells everybody which window comes to the front. When that is its Start, and the key is ours, theirs is closed with the
command its button has, and ours opens (`shell/start.rs`). While theirs is open, Windows gives the keyboard to nobody else, so it has to go first. If
ours was open already, the key was meant to close it, and it stays closed. Win+E and the like, and Alt+Tab, are left to Windows there.

Theirs would be seen for a fifth of a second that way. But its search gets the keyboard some 35 ms before the window of Start is uncloaked, so that is
the moment to make the window see-through (`platform/veil.rs`), as is done with the taskbar. It can be seen again as soon as it is closed, and after a
second whatever happens: if it could not be closed, it must not lie there unseen with the keyboard. The guard, the next start and `--restore` do the
same for a Smooth that ended in between. Search is another window of another program, and is never touched.

Who wants the Start menu of Windows can have it. Then the hook leaves Win alone and Ctrl+Esc to Windows, nothing is closed any more, and our button
presses Ctrl+Esc: a hidden taskbar may not listen to its own command.

Not everything that changes the volume is a key. A gesture on the touchpad goes straight to Explorer, which shows its bubble. When that window
appears and the volume changes at the same moment, the window is hidden and the pill speaks instead (`core/bubble.rs`). One without the other is
somebody else's business, such as a program that sets the volume by itself.

The keys for the brightness never reach a program at all, and by the time Windows tells of a change its bubble has been seen. So
`platform/indicator.rs` keeps that window transparent for as long as the pill does the talking. When it opens and the brightness changes at the
same moment, it is closed and the pill speaks (off until somebody wants it); otherwise it is about something else, such as flight mode, and can be seen 150 ms later. A
brightness that changes by itself has no window, and nothing is said. The guard and `--restore` make the window visible again.

## Fingers

A finger arrives as pointer messages and never becomes a mouse: a mouse would stay where the finger was lifted, light things up and open
previews there. What it wants is decided once, in `core/finger.rs`: a tap is a click, resting is the right button, sideways on the bar or on
a slider drags, up and down scrolls. A list that was pushed goes on with a spring whose stiffness follows from its speed and from how far it may
go, so it neither jerks when the finger lifts nor runs over the end. Pens still arrive as the mouse.

What would leave with the pointer, such as a bar called from the edge, stays four seconds after a finger was there.

Tapping a field calls the keyboard of Windows. Where it covers the bottom of a screen, that screen is that much lower until the field is left, so
the bar and its panels move above it. In other programs Windows shows that keyboard by itself, and has no public way to ask for it there.

## The language of the keyboard

Windows has one for every thread, so the label tells about the thread that is typed into (`platform/keyboard.rs`). That is not always the
one the window belongs to: an app from the Store sits in a frame of somebody else, and a console says it belongs to the program in it. For
the console, the window of its input method knows better.

No message tells other programs of a change. The hook gives a hint after the keys that may have made one, the shell hook of Windows sends
`HSHELL_LANGUAGE`, and another window in front is a reason too. Each time a thread of its own looks twice, 60 and 240 ms later. How an input
method writes (あ or A) has to be asked of the other window; that waits 100 ms at most, and only happens for languages that have such a thing.

## Sticks and disks

`platform/drives.rs` lists what can be pulled out: what Windows calls removable and has a medium in it, and fixed disks on USB or FireWire, but never the
one Windows runs from. It is read when a letter comes or goes and when the quick settings open; no rights are needed. Ejecting asks the device
manager of Windows for the whole device with all its letters. A card in a reader is locked and dismounted instead, or the reader would be gone with it.
Windows refuses while a file is open, and the pill passes that on.

## Music in the pill

Pointing at the music brings its keys, 140 ms later, so that a pointer passing by changes nothing. The pill keeps the width it had (`state::Keys`)
until the pointer leaves, also when the next song has another title. Otherwise the keys and the neighbours would run away from the pointer.

The keys come only if somebody has switched them on (`pill.keys`), as they change what pointing at the pill does. A player that is left out
(`pill.quiet`) is left out of the island of the music as well.

The words of a song can be read in the pill, one line at a time, and in a list in Home (`pill.lyrics`, off from the start). They are the same ones that
stand beside the player at the top of the screen, looked for in the same place and by the same rules: see *Lyrics* below. The pill and Home only hear of
the next line, not of single words, and only while they can be seen. All lines share one width in the pill. In Home the list is brought to the line that
is being sung when that changes (`Out::centre`), so one can scroll it in between; beside the player it follows by itself (`Out::follow`).

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.
A menu has the keyboard for the arrow keys. It gives it back when it closes, unless a panel is open next to it or the entry brings a window or a panel
(`brings_nothing` in `shell/acts.rs`).

What asks for administrator rights from the background gets no prompt at once: `consent.exe` waits in a minimised window that flashes on the taskbar.
So whoever starts something as administrator names our window as the one that asks, if it has the keyboard, and a prompt that waits all the same
counts as the new window. One that waited before does not, but the pill says so for as long as it waits, though not over a full screen. It is opened with the command the taskbar sends, `SC_RESTORE`.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things, or for fewer or more if somebody wants that; what
is kept for good does not count. What is to be forgotten after some days goes with the minute of the clock, so nothing runs for it.

The list and its pictures are sealed with the key Windows keeps for the user (`platform/vault.rs`), so another account, or a disk in another
computer, shows nothing. It does not help against programs of the same user. What older versions wrote is read as it is. A picture that another
program is to see, because it is dragged out, opened, drawn on or shown in its folder, becomes an ordinary file before that and stays one: nobody
knows how long the other program comes back to it. A list that cannot be opened is put aside as `stash.bad`.
If Windows cannot seal it, it is written as it is, and the pill says so. In a folder of one's own (`SMOOTH_HOME`) nothing is sealed.

Text that looks like an access key, a token or a private key is not remembered (`core/secrets.rs`). The patterns are few and strict: a commit, an address
or a page about passwords has to stay. The text in a picture is read by Windows on this computer (`platform/ocr.rs`), and QR codes are made by
`core/qr.rs`, at the lowest level of correction and up to 858 bytes: more would be too fine for the camera of a phone.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If somebody presses Ctrl+V during the wait, that was it. If the window does not come, or runs as administrator, it stays with
copying, and the pill says so.

A browser drags a picture as names and contents of files that do not exist yet, next to its address as text; mail programs do the same with
attachments. Whatever has the name of a picture is read when it is let go (`shell/drop.rs`), up to 64 MB, because the other program takes it back right after.
It then is a picture like one that was copied. If it cannot be read, its address is kept.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

A download is complete when a browser gives the file its real name, after one such as `.crdownload` or `.part`. While the switch for it is on, a
thread sleeps until a name in that folder changes (`platform/downloads.rs`); it never looks by itself. A click opens the file, but one that would
start something is only shown in its folder.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

Files that come the other way, onto the pill, are offered more than the stash (`core/drops.rs`, `views/drop.rs`): one archive, and for pictures
another format or a smaller size. The stash lies where the pill was and is also what happens beside the offers, so dropping without looking does what
it always did. `platform/convert.rs` does the work on a thread of its own and never touches a file that is there: it writes to a new `….part` next to
the original, and moves that to the first free name when it is complete, which fails if somebody else was faster. Where nothing can be written or
would not last, in temporary folders, the result goes to Downloads. While a file is unfinished, `unfinished` in the data folder says so, with its
number on the disk. The next start removes those a crash has left, but only if the name still leads to that very file and nobody has it open.
Pictures lose their EXIF data on purpose, because it can say where they were taken; they are turned upright first. `core/zip.rs` writes the
archives, because the `tar` of Windows crashes on names in Japanese.

Files let go on an app are opened with it (`apps::open_files`), folders too; what it makes of them is up to the app. An app from the Store gets them
through `ActivateForFile`, everything else as arguments, each of them in quotes. The way of Explorer, the `IDropTarget` of what they are dropped on,
was tried and is worse: the apps in the list of Windows have none, a shortcut to a folder moves the files there, and only names with a space are put
in quotes, so that a script runs what stands behind a `&`. A shortcut is started itself, for the sake of its folder and its rights, unless there is a
`%` in a name: Windows would fill in variables. A script never gets such a name, nor more names than it can take. If there are more names than a
command line holds, nothing is started, and the pill says that it did not work. Where nobody takes files (`tasks::takes_files`), the words beside the
pointer say so and letting go does nothing. That goes for games of Steam, for shortcuts to pages, documents and folders, and for Explorer, also by its
path: it would start a program that it is given. Its window still comes forward after a moment, so that they can be dropped there. We only ever answer
with a copy, so nobody takes away files where they come from. Whether something is a folder, or there at all, is only looked up once they are let go,
on the thread that starts the app, because a disk on the network can take its time.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and makes its windows entirely see-through, which
   lets the mouse through as well. While the file exists there is something to put back. To Windows they stay windows that are shown: without
   one, programs that change the keyboard layout stop working. A property on each window says what was done and what it was like before.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes. After a crash it starts Smooth again, but not when it
   crashed within a minute, and not after the third crash in a row with less than an hour between them. Then the taskbar stays with Windows.
3. If both die, the next start (or `smooth --restore`) finds the file.
4. A panic goes back up the stack, in the release too: that closes the port of a sign-in, frees what others wait for, and tells whoever listened that
   nobody speaks any more. So a thread of ours ends alone; one feature stops and the rest goes on. The exceptions end the program: the main thread, those
   of Windows, which have no name, and the ones that catch the keys and hold the icons, because without them there would be no way back to the taskbar
   that is hidden. The same goes for a panic that Windows is waiting behind, which cannot go up. Then the files are still written, the taskbar is given
   back, and the guard does its part (`ends_all` in `shell/main.rs`).
5. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again. It is told to hide itself only if it does not already:
   being told makes Explorer arrange its taskbars anew, and it may show one of them again over that.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

The bar reserves its strip as an ordinary app bar, so maximised windows end above it. How high that is depends on the distance from the
edge, which one can choose; the windows hear of a new one only when the slider is at rest. A bar that hides by itself reserves nothing.
Explorer does not always say so when it drops the strip, so the look every two seconds (see *Hiding*) compares the work area too, and asks for
a new strip. It does so once Explorer has answered, and up to five times until a strip has held for a minute, because each time moves maximised windows.

Windows takes what is maximised along to the new room, but not every time: we have seen it leave all of them where they were, with a gap at the
edge or under the bar. So once the room has changed, on the way out, too, and by the guard after a crash, whatever has not followed is moved by
as much as each side of the room has (`layout::follow_room`). Only a window that filled the old room exactly is touched, and none that is full
screen.

A bar can lie on one strip of glass from side to side, always or while a window fills the screen. The strip is exactly as high as what is
reserved, so no line of the desktop shows between it and a maximised window. The islands on it give up glass, shadow and rim of their own
(`Glass::bare`) and move to the middle of the strip; a panel that grows out of one has them back while it is open. Next to something full screen
there is no strip, and without the setting it is not even built. It is as high as the row needs (`Bar::strip`), so with nothing but summaries it is
lower, and with nothing but details there is none. What does not fit into it, and a detail, which is a part of the edge, keep their own look (`Overlay::lies_in`).
It takes the clicks between the islands; the right one opens the list of all of them.
When our tray host forwards an app bar message to Explorer, it re-allocates the shared `APPBARDATA` block for Explorer's process and
copies Explorer's updated rectangle back, so in-process, elevated, and third-party app bars work without spawning helper processes.

Windows asks every shell hook where a window goes when it is minimised (`HSHELL_GETMINRECT`) and waits only a moment for the answer. The
main thread may be waiting for the next frame then, so the hook has a thread of its own (`win::listener`). It knows where the icons on the bar
rest and passes everything else on. The animation is still the one of Windows.

## The profiles of a browser

A window can have an app id of its own. Browsers give the windows of every profile but the first the id of the browser and something after a
dot, and next to it the name, the picture and the command of the profile (`RelaunchCommand` and its siblings among the properties of the
window). `wins::profile` reads those, and such a window goes to a button of its own. One that is pinned or hidden is kept in `bar.profiles`,
as nobody can be asked while it has no window. Screen time counts for the browser.

## Windows that are left out

A program can take its window off the taskbar with `ITaskbarList::DeleteTab`, which also puts the property `ITaskList_Deleted` on it. Explorer
goes by a list of its own that nobody can read, so the two may disagree. `wins.rs` says why a window should be left out, and `shown` in
`core/tasks.rs` decides: it stays out unless its app is in `always_show`. The same goes for windows that let clicks through. Tool windows and
windows that belong to another one are never offered.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- A pill that comes out alone takes the middle of the screen itself, or the end of the bar it is at, and slides to its place in the row if the
  rest of the bar follows.
- Told to show nothing at rest, the pill is not in the row at all (`State::pill_away`). It comes over the edge like one that comes out alone,
  once its neighbours have begun to make room, and a panel that grows out of it brings it back for as long as it is open.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly.
  The thin line that can be left in its place keeps the window there, though never next to something full screen,
  nor while the pill is there or its mark, which stand in the same place.
- The input window keeps a thread of two pixels along the edge. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away. At the top and at the right, the thread leaves out the corner with the buttons of a
  window.
- If it is told to, it also comes out while a program wants the user (`State::alerts`, the same that turns the line amber), and stays until that is over.
  Not over something that is full screen, and not while nothing is to disturb.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view. On the screens a game leaves free the bar still takes clicks.
- In Xbox mode every screen counts as covered by a game, and the bar reserves no space. Windows says when that mode begins and ends.
- Pointing at “Show desktop” shows the desktop by the same effect of Windows as the preview of a window, if peeking is on.
- “Show desktop” puts the desktop in front of a program in full screen without minimising it. What is behind the desktop covers nothing.
- The window of a screenshot tool lies over everything, the bar too, and the taskbar would not show it. The bar stays where it is below it, instead of
  leaving and coming back for every screenshot.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Smooth listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest,
  or every 30 seconds while the screen is off or locked.

## Islands that hide

Each island can be told what is to be seen of it while nobody needs it (`Bar::rest`, `core/stand.rs`): all of it, a *summary*, or
a *detail*, which is only a mark at the edge. One for which nothing is chosen comes and goes with the bar and is not touched by any of this.

- A pure function (`Stand::of`) says how an island stands: out, summary, detail, detail afloat or away. `stand` in `shell/overlay.rs` puts together what is
  known about it, for the music too. `What::Line` and `What::Brief` are what it looks like then, on the same glass.
- A summary is a small pill of the glass of the bar, 26 units high, with its middle on the line of the others. With no island beside it that is whole
  while nobody needs it (`Bar::low`) there is no such line, and it lies nearer to the edge, 5 units of the usual 8 (`Bar::lower`). What is out is an island like any other, in the same place, and so is a panel that grows out of it.
- A detail is a mark of 74×4 units that hangs on the edge. For the whole bar one can choose that it floats 3 units off it instead (`Bar::finish`,
  *Capsule*). On a window that would look like something of the window, so there it sinks to the edge and is the same as the other one, and rises when
  the window has gone. An island that stands upright at the side floats then as well. Nothing else depends on this choice, so the settings show it only
  while there is one of the two.
- `Bar::joins` says what hangs on the edge. `layout::joint` is the glass that is needed, for all that an island can become, so it gets another one only
  when it is told to rest in another way.
- The row is laid out as if nothing were out. A detail keeps the place of its island, so nothing moves when that comes out; for a
  summary the others make room (`widen`): in the middle to both sides, at the ends towards the middle, and another row only when it is touched.
- Neighbouring details share one mark and come out together, since nobody could tell which part of it is whose. Each has a slice of it
  (`stand::slices`), side by side in whole units: glass on glass would show. Each keeps its name for a screen reader too. While they are out, the gaps
  between them and the place of the mark still belong to them, or they would go back under the pointer. With one of them out for news, the others share
  a mark on each side of it.
- The mark takes the pointer only where it is seen, and down to the edge where it floats, as all islands do. The pointer calls it after 30 ms, or at once where another
  screen begins behind the edge: it does not stop there. What was called goes back 400 ms after the pointer has left the whole row, never one by one.
- A summary lies on the tabs of a browser, so it shrinks to a detail while a window reaches it. Only for this, for a detail that floats and for the music are moves of
  windows listened to (`Bar::gives_way`). Which windows lie under it is asked for the place where it rests (`Overlay::rest_area`), not for where it is now.
  A shared mark floats only while none of its islands is covered.
- The strip kept free of windows is as high as the row needs: nothing for details, 36 units for summaries at the usual distance (`stand::strip`).
- An island comes out by itself only with news: the pill as always, the apps when a window newly asks for attention, the music for
  three seconds with another song, the notifications with a message, a call that is only a detail for three seconds when it begins and when one of its first two buttons changes. Do not disturb, focus and full screen hold for all of them, and nothing takes the keyboard.
- What only a detail is left of measures nothing. The numbers are asked for when it comes out.
- Win+T lists the islands by name while any of them hides. Otherwise the key stays with Windows.

## Choices for one island

What can be chosen for an island is written down once, as rows (`island::rows` in `views/island.rs`). The page of the island in the settings
(`Page::Island`) and the menu of a right-click (`Menu::Island`) are both made from them, so a new choice is added there and nowhere else.

- The page Bar keeps what is about the whole bar. The page Islands lists all of them: those that are there in the order of the bar, then the
  others (`Bar::listed`). `Bar::has` and `Bar::show` are the way to ask and to change that; the music is in none of the rows and counts too.
- An island that is off shows only what brings it back and what works without it. Its page stays open, but a panel of it closes (`orphaned` in
  `shell/overlay.rs`).
- The menu leaves out explanations and what leads to other pages. Its last line about the island opens the page, which has them. A list that can
  get long opens by itself (`Menu::Part`). Below that is what the menu has for the program.
- The page of an island is not listed at the side, where Islands stays marked. The arrow at the top and Backspace lead back (`Page::up`), and Esc closes
  the settings as everywhere. The keyboard goes on at the line it came from.
- The search in Start finds the pages of the settings, those of the islands too.
- What a page or an island can be set to is also what its reset puts back (`settings::keys_of`), after a question. Pins and names stay.

## The island of the music

Unless the bar is at the upper edge, music has an island of its own in the middle of that (`Island::Music`, `views/music.rs`), and the pill
leaves it alone (`Bar::music_apart`, `State::pill`). With the bar at the upper edge, or the switch off, the pill shows music as before.
It is an island that stands by itself like any other, and that is only where it stands without having been put elsewhere (`Place::TOP`). Put
somewhere by hand, it is there with the bar at any edge.

It is black (`Bar::music_color`) where all of it hangs on an edge, whatever the bar looks like: there it is alone and looks like a part of the screen. That is the upper and the
lower edge, and the sides while it stands upright there. Elsewhere it looks as the bar. Told to look *as the bar*, it follows
`Bar::finish` like the islands that hide, and its player floats. Nobody is beside it, so its summary lies 5 units from the edge.

- Upright it is the cover with the wave below it, and no title. A click opens the player beside it, in the glass of the panels, and that stands too: the cover
  above everything else and the words of the song below, as far as the screen is high enough (`music::plan`).
- It is there as long as a player offers a song, on every screen that has a bar, and does not hide with the bar. In full screen it is gone.
- Where a window reaches its place, tabs and title buttons are in the way, so it becomes a line, the same as a detail. A pure function decides
  (`Stand::of`, as for the islands that hide). It can be told to rest in another way, like those; *always visible* keeps it whole. The line takes clicks and moves like any island, so touching it is an ordinary mouse message; the island comes
  out after 160 ms and goes back 300 ms after the pointer left.
- A click opens the player, resting on it does too. Opened by resting, it closes when the pointer leaves.
- The input region is the body of the shape, and what is between it and the edge where it floats. The soft ends of what is black belong to the program below. Files cannot be dropped there.
- It comes over the edge without swinging too far, or what lies behind would show between the two.
- While there is music that gives way, Smooth also hears of moves of the window in front, as with *hide when covered* (`wins::follow_moves`).
- The line shows no wave, so nothing listens to the sound for it. All other waves share one listener.

### Lyrics

Two switches want them, both off from the start: `pill.lyrics` for music in the pill, and `Bar::lyrics`. With that one the open player shows the words of the song on its right, or below. `core::lyrics` knows the service and the format,
`shell/lyrics.rs` whom to ask and when, `views/music.rs` how it looks.

- lrclib.net is asked once for a song that has been there for 700 ms, whether the player is open or not, so that the panel opens at its size. The last
  24 answers stay in memory and nowhere else. After an error it is asked again in 5 seconds, then in 15 and then every minute, and a song that stands still is not asked about again. An answer
  belongs to the song it was asked for and is never shown for another.
- The panel is wider only if there is something to read. For what is not found, instrumental or went wrong it stays as it is without
  lyrics: an empty place with an excuse in it is worth less than none. While the next song is looked up it keeps its width, so it changes at most once
  for a song. With less than 200 units for the words the player is alone.
- Getting wider is a change of page. The glass grows from its middle, and painted in place the player would jump aside.
- The words are the scrolled part of the panel (`Out::body`), and `Out::follow` says how far. The compositor scrolls and fades them, as in any
  list; there is nothing in the parts that blurs single lines cheaply, so they only fade.
- `Tick::Sung` is set for the moment the next word or line begins, only while the song runs and the panel shows it, and again after every painting. So
  a pause, a seek and a corrected clock need no code of their own. To be right to the word, the clock of the player is corrected from 0.3 s on.
- Words light up whole when they begin. `Painter::verse` turns bytes into places in UTF-16 and never lights half a cluster.
- Words without times stand still and are scrolled with the wheel. Elsewhere on the player the wheel is the volume.
- Lines are list items for screen readers, the sung one is selected, and Tab only stops at that. Nothing is announced: it would talk over the song.

### Spotify

Whoever has Premium can connect an account of their own, for a heart, a queue and other devices in the player. `core/spotify.rs` knows the service, `platform/spotify.rs`
signs in and keeps the tokens (`Account`), `shell/spotify.rs` decides whom to ask and when, `views/island.rs` has the lines on the page of the island and
`views/music.rs` the three buttons.

- The user registers an app with Spotify and gives its Client ID, which is no secret and stands in `config.toml`. Without one no token is read and nobody is asked.
  What is no Client ID counts as none, and the page says so. There is no Client Secret, and nobody asks for it.
- `Stage` is how things stand, and the page has one line for each, so a second *Connect* cannot be there while a browser is waited for.
- *Connect* takes over a Client ID that is still being typed. The sign-in begins once its account is open; until then the page waits as for the browser, and *Cancel* or another
  Client ID ends that too.
- Another Client ID, or none, ends the sign-in that waits and deletes the tokens of the old one before the next account is opened. That happens on a thread, one
  after the other (`exchange`); whoever types on in the meantime makes the ones before not count.
- The same is made up for at the start, for settings that were changed while Smooth was not running: tokens of another Client ID go, and all of them if there
  is none. Not if the settings could not be read (`Config::load_told`) or nobody can read the tokens at the moment: neither says anything about the account.
- Every answer carries the number of its account and the song it is about (`Id`). One about another song is kept for that song and never shown for this one.
- Nobody is asked but while the player is open, plays from Spotify's own app and has a title and an artist: at once when it opens, 700 ms after the song has
  changed. No clock repeats it. Spotify may be behind and still name the song before; then it is asked once more, 3 seconds later. The last 24 answers stay in memory.
- What came to nothing is asked again when the player is opened the next time. So is a song whose answer is older than a minute, because it may have been liked
  on a phone, and one where the answer to a press was lost. What is known stays on the screen meanwhile, and a press counts more than the answer to any question
  from before it.
- The heart shows at once what was pressed, and goes back with a word if it did not work. One request at a time: pressed again in the meantime, only
  the last wish is sent.
- Until the answer is there, and for what cannot be liked, there is no heart. Its place is empty anyway: lying between two buttons, upright on a corner
  of the cover. So nothing moves when it comes.
- The queue stands where the words are, with the size they would have, also with the words switched off. Where they do not fit there is no button for it. With the next song
  it is what was up next without that song, until the new one is there. The player always opens without it.
- The devices stand in the same place in the same size, and only one of the two lists is there. Their button lies left of the one for another player, beside the
  artist; upright it takes a free corner of the cover. The row of the keys is full.
- The devices are asked for when their list is opened, and forgotten when it closes: they come and go, and so do their ids. One that takes no orders
  (`is_restricted`), or has no id, is shown but cannot be chosen: whoever sees it in Spotify looks for it here too, and it may be the one that plays.
- Moving is `PUT /me/player` with one device and without `play`, which keeps playing what plays and leaves paused what is paused. Spotify says yes before it has
  happened. So the list says *Moving here…* and leaves the mark where it was, and Spotify is asked 1, 3 and 3 seconds later what is active, each time only if it was
  not that device yet (`LOOKS`). Then it is left at that, and said. One move at a time, and none is tried again by itself.
- After a move Spotify's app may go on showing the song to Windows, and then nothing changes here. If it falls silent within a minute, what it showed last stands in
  for it (`Gone`), without keys and without a time, or there would be no player left from which to go back. A player that plays, or Spotify's own once it is
  back, takes its place at once, one that only waits does not. It stays three hours at most. After a move that was made in Spotify itself nothing stands in.
- Where it plays is only known from the last answer, or the last move Spotify has agreed to. As long as that was certainly not a computer (of two computers nobody can say which one this is), and nothing of
  Spotify can be heard here, Home has no volume for it, and the list says that the wheel turns that of this PC.
- An account that is signed in may still not be let in: without Premium, or if it is not among the users of the app. Then there is no heart, and the page says why below
  *Connected* until an answer comes.
- Spotify ends a sign-in after 180 days. Then the page says so and offers to connect again.
- No token, code or name of a song or a device is in a message, a log or a panic. The types for tokens and codes cannot be printed at all (`Secret`); `Song`, `Queue` and `Device` can, for the
  tests, and nothing prints them.

## The island of the notifications

What programs have to say can have an island (`Island::Notifications`, `views/notices.rs`). It is an ordinary one, in a row or anywhere, and there only while
there is something: without notifications it leaves no gap, takes no clicks and runs nothing. New settings have it at the right end of the bar. Settings
from before it are not changed; there it is switched on like any other island.

- `core/notices.rs` decides what is shown and for how long. It is told what there is and has no clock, so one tick (`next`) is enough, and none at rest.
- At rest it is a detail unless told otherwise. A summary, or all of it, is the icons of the last three apps and how many messages there are.
- With a message it comes out to a card, however it rests, also from under a window, and goes back to how it was. One after the other from the same sender are one
  card with a number. Each sender has a turn, as long as is chosen but 6 seconds at most if others wait, and after three turns it goes back; what does not fit in
  is told as a number. Then it stays back for 10 seconds, and what comes meanwhile waits for the end of them. A stream of messages would keep it open for good otherwise. With the pointer, the keyboard or its menu on it, it stays.
- The card is the island itself, grown (`Arrives::Grown`), if no other island has to move for that. Where panels float, in a row without room, for an
  upright island and while something else is open it is a piece of glass beside the island (`Arrives::Beside`).
- A click on the card opens what the message belongs to, a click on the island the list by app.
- Who tells: the island on every screen that has it, the pill or the card in the corner on the others (`State::who_tells`). So a message is never told
  nowhere, nor twice on one screen. While the islands are arranged, or access is not allowed, all is as if there were no island.
- The pill keeps what is not in the list of Windows: volume, timers, codes, downloads, agents, a tray icon that speaks by itself. A tray icon waits two seconds for
  Windows to file its message, as that is the same one.
- Only counted, and not told later: whatever comes with do not disturb (ours or that of Windows, which tells of a change by itself), in a focus, while others see the screen, on
  the lock screen, while the list is open, and in full screen unless that is wanted (`alerts.over_full`).
- `alerts.shows` says what a message shows: everything, or only who it is from, and `alerts.shows_of` the same for one app. `Notices` gives out nothing else
  (`shown`, `groups`, `say`), and what paints a notification elsewhere asks `State::seen`. What Smooth itself says is not touched by that.
- A message is said once for screen readers, with what may be seen of it.
- While it is on, the banners of Windows are put away, as below. If Smooth may not read the notifications, they stay, and the island says so once and
  leads to the settings of Windows.

## The island of a call

While somebody is in a call, the program it goes on in can have an island (`Island::Call`, `views/call.rs`), with the buttons that program puts below its
preview. It is an ordinary one, in a row or anywhere, and without a call it leaves no gap and runs nothing. New settings have it beside the pill. Settings from
before it are not changed; there it is switched on like any other island.

- `core/calls.rs` decides what a call is. It begins when a program has the microphone and one of its windows shows such buttons. A player has only
  the buttons and a recorder only the microphone, so neither is one. It goes on as long as the buttons do, since some programs let go of the microphone while
  one is muted, and ends 1.2 seconds after the last of them has gone, or at once with the window or the program.
- A program without such buttons gets no island. The sign for the microphone in the status island is there for all of them, and stays beside a call too: it says
  what Windows knows, and goes out when the program lets go. The pill says nothing about a call.
- What a button means is only known to the program, so nothing is guessed from its picture or its tip. Both are shown as they are now, and one colour alone is
  turned to what can be read on the glass, as in the previews. A click goes the same way as there (`Act::Thumb`, `Row::press`): to that button of
  that window by its id, or to nobody, and never takes the keyboard from the window in front.
- Whole, it is the app and the first two buttons; upright without the name. A summary is one button, with the signs of those two. It is whole unless told otherwise, whatever
  the bar does: it is only there while it is needed. When there is not enough room, it goes last of those that can go.
- A click beside the buttons opens the panel, with all calls and all of their buttons. Its first line brings the window to the front. The tiles have room
  for two rows of a name from the start, so none moves when it gets another one.
- Of two calls the one that began last is on the island. A program has one call, however many windows it has.
- Nothing asks at intervals. Windows tells of the microphone (`platform/privacy.rs`) and programs of their buttons, and one tick is set only while the buttons
  of a call are gone. Nothing of it is written down.
- A program that was open before Smooth has told its buttons to Explorer only, and there is no asking for them. Its calls are seen once it has been started again.
- While the islands are arranged it is there with an example.

## Rows

The bar has three rows of islands: one in the middle of the screen, and one at each end (`bar.order`, `bar.left`, `bar.right`; an island is in
one of them at most). `core/layout.rs` places them.

- The middle row is centred, whatever is at the ends. It steps aside only when one of them needs the room, and they never lie on each other.
- When there is not enough room, the apps take fewer places first, down to four. Then islands go: those that are read before those that are clicked, and
  of these the one furthest from the pill, and a call last of all. The pill, the apps and the clock always stay.
- A panel that grows out of an island at an end opens towards the middle, and moves only those it touches.
- A dragged island goes to the place that would be closest to where it is held (`drop_at`). That is worked out from the pointer alone, not from what the
  bar looks like in the meantime, or a wide island would jump to and fro.
- Out in a corner of the screen a click means the island next to it.
- Which row an island is in is one of its choices (`Part::Place`), so its page and its menu have it. The music hangs by itself and is in none.
- An island that hides does so in any row. While one is dragged it is whole, and what is only a detail counts with the width of its island.
- A row may be empty, even all three (`Bar::in_rows`). Then no strip is kept free of windows.

## Islands anywhere

An island can be pulled off the bar and put anywhere on the screen. `bar.places` says where, one entry for each, and a wrong entry costs only itself.
Without an entry nothing is any different. The island keeps its place in its row, which is where it goes back to, and what is switched off keeps the
place where it stood.

- A `Place` (`core/place.rs`) is one of nine anchors and how far the island is from it, inwards. So it stays in its corner on every screen,
  whatever its size, and grows away from that corner. There is one place for all screens.
- Where it can be is the screen without its margins and without the bar (`layout::free`). Another edge or height of the bar moves it along.
- The drag is a pure function of where it began and where the pointer is (`core/drag.rs`): on the bar an island only changes places in its row, it
  comes loose 32 units away, and goes back into the row within 16. Two distances, or it would flicker between both. The edges, the middle and the
  lines of the other free islands draw it to them from 12 units, each direction by itself, and a thin line shows what has caught it.
- While it is dragged the settings are changed only in memory. They are written once, on drop. Esc, another button, a lost capture, another change
  of the settings and anything that starts the bar over put back what was there before (`App::put_back`). Esc is asked for by the tick that is there while dragging anyway, as no
  window of ours has the keyboard then.
- The glass under the pointer has no spring, or it would lag. What it does on its own, being caught or coming loose, is a jump that a spring makes
  up for (`Glass::leap`).
- `Bar::edge_of` is the edge an island opens away from, and there is one for each: panels, labels, previews, menus and lists ask for that and never
  for `bar.edge`. At the left or the right edge of the screen that is this edge, so an island stands upright there and has the form of an upright bar.
  Anywhere else it is the upper or the lower one, so it lies, also next to an upright bar.
- `Bar::hangs` is the edge an island hangs on, if any: one it is within 12 units of, whichever anchor it has. In a corner the upper or the lower one
  wins. Beside the bar the edge belongs to that, so in a corner there the side is left. Where it hangs it can be a detail, becomes a line under a
  window and comes over the edge. Everywhere else a detail would be a part of nothing, so it is a summary there, also over windows, and it fades
  instead of coming over an edge.
- An island at the side can be told to lie (`Bar::upright`, only that is written down). There is a row for it in its menu and on its page while it is there.
- Upright ones touch the edge and are one with it (`Bar::merges`), or float beside it as a capsule. Their panels open beside them, into the screen, as
  those of an upright bar (`layout::beside_it`), and a pill that has news lies down into the screen, in its place. All kinds of islands have this form.
- In the hand it turns when the *pointer* is within 36 units of the side and lies again beyond 52 (`place::side`), so its own width, which changes with
  it, has no say. Its sizes for both are known before (`drag::Around`). The held point stays under the pointer, on the way from one form to the other its
  part of the length is kept. Neither happens in the corner of an upper or lower edge that is not that of the bar, or it would hang there. A
  wide one that is held in its middle keeps clear of the side until the pointer gets there.
- An upright one gets new glass when it turns, since the way its light falls and its parts lie are made once (`Overlay::swapped`).
- What lies at the side comes and goes over the side but opens up or down. So its glass keeps a corner in place and not an edge (`layout::root`), and
  its shadow falls down like that of any other. `Bar::stands_on` tells it apart from what has all of itself on its edge.
- Without a choice an island comes and goes with the bar, wherever it is. The music follows no bar: away from the edges it stays. In full screen all are gone.
- Panels grow out of an island that stands by itself, over whatever is there. Nobody makes room for them.
- Islands can lie on each other. Whoever puts them there means it, and what is open lies above the rest.
- *Lock the layout* (`bar.locked`) holds these too. It is in the menu of every island. *Back to the bar* is one of the rows of an island, and the
  page Islands puts all of them back, after a question. A ready-made layout does the same, but leaves the music.

## Arranging the islands

All islands can be arranged on the whole screen (`shell/src/arranging.rs`, `views/edit.rs`). The way in is in the menu of every island and on the page
Islands. The screen gets darker, every island stands there whole and bright with a frame and its name, and a panel in the middle has what is for all of them.

- Everything is tried out in a draft (`core/draft.rs`). `State::cfg` is the draft meanwhile, so the screen is drawn from it like from any settings.
  `Draft` knows what the file says, `App::save` writes nothing but that, and so a crash leaves the settings as they were.
- `App::set` asks who changes something (`arranging::put`). What is done in the panel, on the islands or in their choices is a step of the draft. Anything
  else, a pinned app or the file itself, is written down at once and goes into every step (`Config::over`), so neither Save nor Cancel loses it.
- What has to know that something belongs to the draft goes by where it was clicked (`App::tries`), not by what it is.
- One step is one step for undo: a drag, a choice, a mode, an arrow key. A slider is one when it is let go.
- An island is dragged by `core/drag.rs` as always, at once and also with the layout locked. The panel is only a hint then, a quarter down the screen, as the
  middle is what islands snap to. Letting go on it puts the island away. If an island is in the middle afterwards, the panel stands beside it (`tags::panel`).
- How an island will rest is said on its name, since here all of them are whole. Names lie on no island and no other name (`tags::place`), and stay
  where they are while something is dragged past them.
- The eye puts an island away on all screens. Taking it out brings it back on this one, even if it was left out there.
- Esc ends the innermost thing first (`draft::back`): the drag, the choices, a question, and then all of it. If something was changed the panel asks before,
  and so it does when something else wants to open. *Cancel* means what it says and does not ask.
- The input window covers its screen, so nothing below gets a click, and the small ones of single islands are empty. `hit` knows only the choices, the
  panel and the `Stage`: a surface without glass, as large as the screen, that has the names and a place for each island. Nothing that is on an island
  can be pressed. A live wallpaper may take this for a program in full screen and rest.
- The dark layer is painted again only when something on it changes (`ground_key`), never for a step of the pointer. It and the frames go once they have faded.
- The windows are not moved about while islands are tried out: how much of the screen is kept free changes when it is over.
- Other screens follow the draft. When a program fills the screen it is on, it ends, and what was changed waits for the next time, as long as the program
  runs. A screen that is unplugged hands it to another one.

## An upright bar

At the left or the right edge the bar is as narrow as it is high elsewhere, and its rows stand below each other. There is one translator for this,
`Edge` with its `Seat` in `core/layout.rs`: a place is so far along the edge, so long, so far from it and so deep. Everything about the bar is said in
these words and turned into `x` and `y` at the end, so there is one bar and not four. Another edge begins all windows anew (`App::start_over`).

- Text is never turned. `Flow` in `views/bar.rs` puts the parts of an island next to each other or below each other, and where that is not enough
  the upright form stands next to the lying one. Meters are always compact there, and names next to icons are left out.
- The pill has a short form in the column. When it has something to tell it lies down into the screen, in the form it has everywhere, over the
  windows (`State::pill_lies`), and none of its neighbours moves. What lasts, such as music or a timer, lies there for 3.5 seconds when it is new and
  while the pointer is on it. Where a panel is open, the short form has to do.
- The column cannot grow into a panel, so all panels open beside it. They unfold from their island and go back into it.
- There are neither summaries nor details in the column (`Bar::rest_of`): both live from lying low at the edge of a row. What was chosen stays in the
  file and counts again when the bar lies. The music keeps its island at the upper edge, whatever side the bar is on. An island that stands upright by itself has both:
  its summary is as wide as the column or less, with the value below the icon.

## From right to left

A language that is read from right to left (`@direction = rtl`) turns the whole layout around, and there is no switch for it. The views know
nothing of this. They count from the left as ever, and two places mirror what they do:

- The painter mirrors the place of everything it draws (`Painter::at`), and gives each text its direction: one with Arabic or Hebrew letters is
  read from right to left, any other from left to right, and names inside of it are the work of DirectWrite.
- `Ui::done` mirrors the record of the view once: what can be clicked, dragged, scrolled and typed into. From there on, everything is where it is
  seen, for the pointer, the focus, the animations and the readers of the screen.

What belongs to the layout goes with it: sliders fill up from the right, the scroll mark is on the left, a curve has its newest value on the
left, menus open to the left of the pointer, and the arrows that point back and on are changed for each other. What means the same everywhere stays:
pictures, rings, clock times, QR codes, the digits of a code, the keys of a player and how far a song is. A view keeps such a thing with `Ui::fixed`.

- The lying bar is mirrored like the taskbar of Windows: the first group begins at the right edge, the clock is at the left. The order that is kept is
  the same, so another language changes nothing in the settings, only the first group is called the right one there. `layout::mirrored` says so to the
  few places that think along the bar. An upright bar stays at the edge where the user has put it, and only what is in it is mirrored.
- An island that somebody has dragged somewhere stays there (`Bar::places`), whatever the language, and so does the island of the music in the middle.
  Only what is in it is mirrored. While islands are arranged, the frames, the names and the thirds of the bar are places on the screen, so
  `edit::stage` counts from the left in every language.
- The arrow keys follow the text in a field, by its first letter, and the layout in a row. Win and an arrow, and going to the neighbour above or
  beside, mean the side of the screen.
- Digits are the ones of the region (`util::zero_digit`) as long as it speaks the language of the interface, or else those of the file (`@digits`). The
  painter puts them in when it draws, next to Arabic letters or alone, so everything behind it counts with `0` to `9`. What was typed or copied keeps
  its own.

## Moving windows

Pointing at a preview can show the window whole, if that is switched on. Windows has no public call for it, only `dwmapi` number 113
(`wins::peek`). It ends with whatever closes the previews, and the guard ends it for a program that is gone.

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Virtual desktops

The public interface of Windows (`IVirtualDesktopManager`) only tells on which desktop a window is. Those that can do more are private and
change from version to version. So the island reads what Explorer writes into the registry (`platform/desks.rs`; the thread that waits for
changes there exists only while the island or the wheel needs it), and presses Win+Ctrl+→ and the like to change something. A notch of the
wheel is a step there, and so is a whole swipe on a touchpad (`core/wheel.rs`).

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Smooth has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Smooth ends.
Now and then Explorer puts its own window in front, above all shortly after we start, and icons sent then never reach us. So whenever ours
has to be put back in front, the programs that have no icon here are asked once more for theirs, with the message that says there is a new taskbar. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

What was running before Smooth has sent its icon to Explorer already. Smooth asks for it as Explorer does after a restart, with `TaskbarCreated`: everybody
at the start, then those without an icon after 3, 12 and 40 seconds, again whenever Explorer's window was in front of ours for a moment, and when somebody opens the
panel with the icons. No window is asked more than eight times, so all of this comes to an end. A change to an icon we never heard of, which Explorer accepts, brings the icon too if it says enough.

Some messengers let their icon blink when somebody writes, and do nothing else. No message says so, but the picture is blank every other
time. Twice within 2.5 seconds is blinking (`core/blink.rs`): the app turns amber on the bar like one whose window flashes, and the pill names it if it does so for windows.
If the app has no window, a click on either is passed on to that icon, because starting some of these programs again gives a second one. When nothing
has come of it after a second, it is started after all. In general a click on an icon in the notification area may just as well open a menu, so for an app that
does not blink this is a line in its menu, off at first.

Menus of Windows stay on top by themselves, but what a program draws instead often does not. While such a window of a tray icon is in front, ours on
that screen go right below it. A window the taskbar would show does not have that effect, or the bar would be gone for as long as it is in front.

## Batteries of devices

Windows keeps the battery of a headset, and of anything with the battery service of Bluetooth, as a property of a device that its driver has made.
Reading it asks nothing of the device itself. `core/bluetooth.rs` finds out which device that belongs to: both carry the same container number, and only
without one the names decide. Quick settings, the island and the rings beside the clock all read it with `net::paired`, the first when they open.

For the other two `platform/peripherals.rs` listens, only while one of them can be seen. Windows tells when a paired Bluetooth device connects or
its level changes (`net::watch_devices`), and only then the levels are read again. Some drivers may change a level without saying so,
so while there is one, it is also read every ten minutes. With no device and no BatteryHub there is no timer at all.

Smooth sends nothing to a device behind a receiver of its own. Each maker has another language for it, none of them is documented for others,
and the same bytes can change a setting on the next model. BatteryHub knows them. It is started only from the folder its installer
wrote down, at most every five minutes, and has 20 seconds and one megabyte for its answer; after none it is left alone for an hour.

## Badges

`ITaskbarList3` in a program looks for the property `TaskbandHWND` on the taskbar and sends what it is told to the window in it, Explorer's list
of tasks. Ours carries a small window of our own there, `SmoothTasks`, which looks at the badges and passes everything on, so Explorer has them too. Explorer's
taskbar gets the same property, since some versions of Windows keep it in front of ours. What was there is noted next to it and comes back when Smooth
ends, and with `taskbar::restore` after a crash; without the noted window nothing is touched. A program that asked before Smooth was there keeps
talking to Explorer until it is started again. How far a program is with something, such as Explorer with a copy, comes the same way.

So do the buttons that programs put below the preview of their window (`ThumbBarAddButtons`), such as to mute a call, and ours show them there too.
They are a strip below the picture, as nothing can be drawn on that, and only the preview of a window that has some is higher. `Cards` in
`views/widgets.rs` says where everything is, for the size of the panel as well as for what is in it. On a screen too low for all windows the strips
are left out first. When a program takes its buttons back while somebody is looking, their room stays until the preview closes
(`State::roomy`), so nothing moves away from the pointer. A click goes to the button as it is at that moment, by its id (`Row::press`), or to nobody.
An app with buttons of its own gets none of our keys for its music. The names of the buttons are shown below them: above, they would be behind the pictures.
A button brings its picture as an icon or, as with Spotify, as a place in a list of pictures that comes by itself, before the buttons or after them
(`ThumbBarSetImageList`). That list is kept as it came, up to 2 MB, since a button may name another place in it later. Without either there is a letter.

The numbers of apps from the Store are not sent to any window. They are in the database that notifications are read from, and `badges.rs` waits for
changes there the same way.

## Search

`core/search.rs` gives every name points for what was typed: the name itself, its beginning, the beginning of a word, first letters, letters
with gaps, and least of all one slip of the fingers. Accents do not count in any language. Commands that end a session and the titles of windows
only match what was typed right. `core/habits.rs` lifts what was chosen before for the same letters.
That can be forgotten in the settings, after a question (`App::forget_learned`). The empty list is written at once, behind whatever was still on its way
to the disk, and what an unreadable or unfinished file has left beside it goes as well (`Writer::save_anew`).

Pages of the settings and tools of Windows are one short table in `shell/search.rs`, with more words for each in every language. Windows keeps a
longer list for its own search, but it took 17 seconds to read the first time and is full of things this computer does not have.
Files come from the index of Windows. If wanted, they come from Everything instead while that program runs: it is asked with a message to its window and
answers with one (`platform/files/everything.rs`). We never start it, and when it does not answer, the index does.

Shortcuts on the desktop count as apps when they start a program and the Start menu does not have it. The names of files that programs keep for
themselves, such as `node_modules`, are left out.

## What Windows knows about apps

- The pins of its Start menu come from `Export-StartLayout`, once, when the user asks for them. Folders are not in there, only the apps in them. Windows
  keeps its own file encrypted, and we leave it alone.
- The folders of its menu are the folders the shortcuts are in (`apps::sort_into_folders`).
- What an app offers in its menu is in a file named after its id (`platform/jumps.rs`). Microsoft does not document what it looks like. So it is read only when
  that menu opens, and the first thing in it that is not a shortcut ends the reading. Many apps list no files there and leave them to Windows; those come from
  `IApplicationDocumentLists`, which is documented, and only the ones on a disk of this computer that are still there.

## Limits and faces

Plan limits are read, not asked for, unless the user wants it (below). `core/usage.rs` turns each source into the same accounts: the files T3 Code refreshes in
`~/.t3/caches` (only the limits; the rest of those files is left alone), the sessions Codex writes down, what Claude Code hands to its status
line, the history the Claude app keeps of its percentages (without when they start over; that is taken from another reading if one knows), the readings Orca keeps in `%APPDATA%\orca` (off at first; of each service only the account it read last), and files or addresses in a format of our own. A folder with such a file is watched, so that a change shows at once. The same account from two sources is one account, with the newer numbers. An
account T3 Code has not refreshed for a day longer than the others is a leftover and is not shown. When its `desktop-settings.json` says that it
works in WSL, `wsl.exe` reads the same files there, every five minutes at most and only while that distribution runs: looking must not start it. Numbers, bars and rings say what is left, unless the settings ask for what is used.

Who has several accounts of Claude gives each a folder with `CLAUDE_CONFIG_DIR`, and the status line of each writes a file of its own, named after that
folder. A session that waits keeps repeating the limits it heard last, so a reading only counts if it is not what the same session said before.

The symbols of services (`views/marks.rs`) are outlines of Simple Icons, which are in the public domain (CC0), as short lists of points and always in the
colour of the text. A service without one has its first letter. Where its program is installed, the panel shows the icon of that.

Claude Code and Codex can be asked for the numbers of right now (`shell/ask.rs`, two switches, both off at first). Codex is asked through the server it brings
for editors, `codex app-server`. Claude Code is asked `/usage`, which it answers by itself, with `--safe-mode` so that hooks and plugins stay out of it; if the
answer ever says that it cost something, it is not asked again until Smooth starts anew. Both only while somebody can see the numbers: at most every ten minutes while the panel is open, every
thirty while they are only on the bar, and not when a file has newer ones. `platform/ask.rs` starts them without a window and gives them thirty seconds. They
live in a job that ends them with everything they started. Neither the keys they sign in with nor the addresses they call are any business of Smooth: a service that has no such
command, or whose terms do not allow another program to start it, is left out.

The agents of T3 Code come from its database, `userdata/statev2.sqlite`. It is opened read-only and only for the length of one query (3 ms on a
database of 1.2 GB), because T3 Code replaces the file when it tidies up, and only after its write-ahead log has changed. The query asks for
titles and states, never for messages. `core/agents.rs` decides what they mean, by the rules T3 Code applies itself. A database this does not
understand is the same as none. One inside WSL is not read: SQLite cannot lock it from Windows, and without the lock it could be damaged.

The sessions of GitHub Copilot come from `~/.copilot/session-state` (or `COPILOT_HOME`), where each has a folder with a list of events that only
grows. `core/copilot.rs` follows it: a session is done when an answer ends that wants no tool, and it waits while a question or a request for
permission has no answer. It reads the kinds and numbers of events and skips the words. Lists can have hundreds of megabytes, so the first look is at
the end only, and later ones at what was added. The files of the last two days are looked at every two seconds, and new ones are searched for every 15.
A crash leaves no event, so a session goes on only as long as the process named in its `inuse.<number>.lock` lives. That process and those that
started it also lead to the window: the one of the app, or the terminal. Nothing is looked for while this is off.

OpenCode keeps its sessions in `~/.local/share/opencode/opencode.db`, which is read the way the database of T3 Code is. Since its version 2 a session
says itself how it goes; before that its last message tells. A run nobody has heard of for a while counts as over. What it needs permission for is only
in its memory, so its own notifications are not held back. OpenChamber lets OpenCode do the work, so its sessions are among them.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`. Everything is read from there: it is opened read-only, with the SQLite that comes with Windows, and only when its size or time, or that
of its write-ahead log, has changed (`core/looks.rs`). Windows could tell when something is written to that folder, but does so many seconds late or not at all while it keeps
the list open, so size and time are asked for every one and a half seconds. Without a change there is only one look a minute, for those that run out. Asking Windows for the list has it write all of it anew, 280 MB each time with 30 notifications,
which a program that looks for changes takes for one. So that is only done when reading stops working, once a minute at most, and not again until something other than the
question itself has changed the file. Then the icon of the app is shown instead of the picture.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is handed to it, or the name
of the notification if it was made with Electron. If it does not listen, the app comes forward instead. A message never puts a window away, as a click on the icon does.

New ones show in the island of the notifications, or in the pill or on a card in a corner. The card lies below whatever is open, and login codes stay in the pill. Whether others see the
screen is only asked when there is something to tell (`platform/privacy.rs`): Windows knows about presentations, screens that show the same, and programs that
take the picture through it. Those that take it from the graphics card go unnoticed.

All banners of Windows share one window. To hide them, it is moved below the screens each time it shows (`platform/wins.rs`). Windows gives it a new
place for the next one, so there is nothing to undo, however Smooth ends. A banner with something to answer keeps its place, and so does one that no
new notification explains, such as a call or an alarm. The island of the notifications has them hidden as long as it is there, otherwise it is a choice.

## Wallpaper Engine

Where it is installed, the panel of the wallpaper has a second side with its wallpapers. Where it is not, nothing is different. The panel
opens on the side that is on the desktop, or on the one chosen last.

- It is asked, watched and decoded for only while that panel is open, by two threads that end with it. The pictures, the list and the
  watch are given back in `demand`, so it does not matter how the panel went. Each opening has a number, and an answer under an older one
  is thrown away. An order is carried out all the same, and the pill tells if it failed.
- It never says whether it is paused. So pause and play are two keys, and neither looks switched on. The mark on a wallpaper comes from
  its own settings file, not from our click.
- Nothing but the button for it starts it. `set` and `control` find out first whether it runs.
- With several screens it decides itself where a wallpaper goes. It numbers screens in its own way, and nothing it writes down says which
  of them is which in Windows.
- The list keeps its order while somebody looks at it, whatever is shown by then.
- Previews come from strangers and are often moving pictures: only the first one is decoded, small, and only for the rows near the view.
  `KEPT` of them stay. That has to be more than are painted at once, or they would push each other out forever.

## Calendars

A `Date` is always a Gregorian one, in the files, in what is typed and in every sum. Another calendar is only a way to show it, chosen under
*Settings → General*: a second one for the small days below those of the month, or one by which months are laid out and days are named. Nothing of
this comes from tables of our own. Windows has it all in its ICU (`platform/calendars.rs`), which is loaded when such a calendar is first needed and
writes a day once: number, month, year, and the way a language puts them together. Where a month begins and ends follows from the numbers of its days
(`calendars::month`), so every calendar of months can be laid out by the same few lines. The lunar ones of East Asia are written as at home, also in
other languages, as Windows does it on its taskbar. Only the Vietnamese one is not in Windows, and is worked out from the moon and the sun
(`core/calendars.rs`).

A week begins with the day the region of Windows says, unless another one is chosen.

## Timers and events

A stopwatch is a timer that counts up, and a break after focus is an ordinary timer. So both are in the same place. Each change is written down at once,
so they also outlive an update and a restart. The sound at the end is the alarm of Windows, played once. Reminders go with the minute of the clock too,
and one that was slept through is still told while its event has not begun. An event only gets a button to join when its text holds an `https` address
of a service known for video calls (`core/ics.rs`): a calendar may come from a stranger.

## Meters

One thread measures the computer, and only while a meter or its panel can be seen: every two seconds for the bar, every second for a panel, every
five next to a game. Hidden, it holds nothing open.

The load of the processor is the number the Task Manager of the same Windows shows. Since Windows 11 24H2 that is the part of the time in which it was
at work. Before, it was how much it got done compared with its normal clock (`% Processor Utility`), which is more when it runs faster than that.

Windows counts for every engine of every graphics card how long it ran for which program (`GPU Engine`), whoever made the card. `platform/counters.rs`
asks for these counters directly. The library that is meant for it (PDH) gives the same numbers, but takes a third of a second and 6 MB to begin with; a
reading takes less than a millisecond either way. `core/gpu.rs` adds up the programs on each engine, and the busiest engine stands for the card. With
several cards the busiest one is shown, and it stays until another has clearly more to do, unless one was chosen by its name. The temperature comes from the
driver through Windows (`D3DKMT_ADAPTER_PERFDATA`), where it tells one, and is asked for only of the card that is shown: a card that sleeps in a laptop
would wake up for it. So one that was chosen does not show it either while it has nothing to do, if it is not the one with the main screen.

The traffic is that of one adapter, the one that leads to the internet or the one that was chosen: what goes through a VPN goes through the real one too
and would count twice. Neither an adapter nor a drive that was chosen is forgotten while it is away. The disk island shows the first drive in the meantime,
the network island nothing, as the numbers of another connection would only mislead.

The list of programs in a panel comes from one answer of Windows about all processes, also those that nobody may open, such as the virus scanner.
`core/stats.rs` counts each to the app it works for, going from parent to parent. A window of its own makes it an app, and so does being started by the
desktop, by a service or by Smooth. The number of a process that ended is given to a new one, so a parent has to be older than its child.

A click on one of them offers to end it, after a question. By then the list may be old, so a process is ended only if its number still belongs to the one
that was started at that moment, and never if Windows cannot go on without it. Neither the desktop nor Smooth can be ended there, nor what belongs to
Windows, unless it has a window.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Smooth does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

**Off in this version** (`update::ON`): the releases are those of the original program, and one of them would take the place of this one.
What follows is how it works when it is on.

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Smooth looks for a new version 40 seconds after it starts and every six hours, and tells about each
version once. It never installs anything by itself.

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `smooth.exe` in this repository with a
SHA-256 sum. A program built for ARM64 looks for `smooth-arm64.exe` instead, so neither takes the file of the other. The sum is the one GitHub works
out for every uploaded file, and nothing is run before it matches. It guards against a broken download, not against somebody who can publish releases
here; that would take a signature.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `smooth.new.exe`, and has to answer `--version` with `Smooth x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. The program is renamed to `smooth.old.exe`, the new one to `smooth.exe`.
3. `smooth.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back, the old version starts, and says what happened.
4. The new copy deletes `smooth.old.exe` once that is over.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

## Files

In `%LOCALAPPDATA%\Smooth` (or the folder in `SMOOTH_HOME`):

| | |
|---|---|
| `config.toml` | settings; read again when somebody else changes it; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | your data; `stash.json` is sealed |
| `spotify.bin` | the sign-in at Spotify, sealed; there only while an account is connected |
| `habits.json` | what was chosen in the search for which letters: the last 400, only apps, tools and pages of the settings |
| `stash` | the pictures that were copied |
| `unfinished` | where files are that are being made from dropped ones |
| `taskbar.txt` | there only while the taskbar is hidden |
| `timer.json` | the timer that is running, so that it outlives a restart |
| `update.json` | which version ran last, and which one you have been told about |
| `claude.json`, `claude-….json` | the last plan limits Claude Code reported, one file for each account |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `smooth --try` starts beside the taskbar and takes no keys.
- `smooth --render <view> out.png [light] [top] [detail] [capsule] [music-bar] [pl|ru] [scale=1.5] [scroll=300] [set=status.seconds=true] [wall=picture.jpg] [screen=1920x1080] [lines=960,540]` paints one view with made-up data and no window: `bar`, `home`,
  `month`, `calendar`, `notes`, `notes-many`, `note`, `menu-system`, `start`, `start-insert`, `start-new-folder`, `start-folders`, `start-folder`, `start-rename`, `search`, `clips`, `clips-pictures`, `clips-large`, `shot`, `drop`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `windows`, `windows-buttons`, `windows-buttons-one`, `settings-look`, `widget-ai`, `widget-batteries`, `batteries-bar`,
  `bar-detail`, `bar-detail-out`, `bar-summary`, `bar-summary-out`, `bar-two`, `bar-two-out`, `bar-detail-over`, `bar-two-over`, `bar-details`, `bar-details-over`, `bar-summaries`, `bar-summaries-over`, `bar-summaries-out`, `bar-mixed`, `bar-merged`, `bar-merged-out`, `menu-rest`, `menu-apps`, `menu-hidden`, `menu-music`, `menu-colour`, `menu-islands`, `pill-timer`, `pill-weather`, `pill-music-lyrics`, `lyrics`, `player-lyrics`, `bar-quiet`, `menu-idle`, `update`, `updating`,
  `music`, `music-island`, `music-brief`, `music-line`, `music-modes`, `music-paused`, `music-plain`,
  `music-words`, `music-words-lines`, `music-words-plain`, `music-words-long`, `music-words-coming`…
  With an account that does not exist: `music-spotify`, also as `-liked`, `-unknown`, `-queue`, `-queue-coming`, `-queue-empty` and `-queue-failed`, and `-devices`, to which can be added `-moving`, `-far` (it plays on one of them), `-gone` (and its app says nothing any more), `-one`, `-many`, `-long`, `-coming`, `-empty` and `-failed`; `player-far` is the card of Home then; the page is `settings-spotify` (no Client ID),
  also as `-bad`, `-ready`, `-waiting`, `-connected`, `-barred`, `-late`, `-ended` and `-stuck`, and what the pill says `pill-spotify-ended` and `pill-spotify-failed`.
  `-over` is with windows beneath, `-out` with an island called. `detail` lets one island hide, `capsule` and `music-bar` are the choices for a detail and for the colour of the music. The glass is painted here: how it blurs, moves and is cut is up to the
  compositor and cannot be seen in these pictures.
  `settings-<page>` is any page of the settings, `settings-privacy-new` the one with nothing learned yet, `settings-islands` the list of islands. `settings-island-<name>` and `menu-island-<name>` are the page
  and the menu of one: `cpu`, `apps`, `showdesktop`… An island stands by itself with `set=bar.places={cpu={anchor="top-right",x=0,y=0}}`, all of them in one
  argument, and `lines` are those that catch it while it is dragged.
  Wallpaper Engine with wallpapers that do not exist: `wallpapers`, `wallpapers-odd` (without previews, long titles), `wallpapers-search`, `wallpapers-nothing`,
  `wallpapers-empty`, `wallpapers-closed`, `wallpapers-starting`, `wallpapers-elevated`, `wallpapers-windows`, `wallpapers-missing`.
  `bar-notices` is the bar with three notifications, `bar-notices-9` with nine, `bar-notices-crowded` one that is full; `open=notices-one` puts a card there. The cards are `notices-one`, `-who` (only who it is from),
  `-again` (several of one sender), `-more` (of several) and `-long`; the list is `notices`, also as `-list-who`, `-list-long`, `-empty` and `-denied`.
  `bar-call` is the bar during a call in a program that does not exist, `call` its panel, both also as `-muted`, `-two` (two programs), `-many` (seven buttons)
  and `-long` (a long name).
  `edit` is the screen on which the islands are arranged, also as `-drag`, `-over`, `-choices`, `-restore`,
  `-leave`, `-none` and `-many`. `screen=1366x768` is a lower screen.
- `smooth --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`. Pictures and the film are put together from these.
- `SMOOTH_HOME` is the data folder. Two copies with different folders can run at once.
- `SMOOTH_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `SMOOTH_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard.
- `cargo run -p smooth-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- An assistant to chat with: not before 1.0. It needs keys, a renderer for answers, and a good reason to be in a shell.
- Updates that install themselves: a shell should not restart in the middle of something.
- Replacing Win+Tab and virtual desktops: Windows has no public interface for them, so the island uses the shortcuts of Windows.
