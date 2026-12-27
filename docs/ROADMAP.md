# NOXEN OS: the 250 ideas

Where each idea stands, from reading the source on 2026-12-22. It is not a test
on the tablet: "In the code" means the feature is there, not that it was tried again.

| Status | Ideas |
|---|---|
| In the code | 66 |
| Written, not built | 91 |
| Partly | 62 |
| Store app | 16 |
| Missing | 13 |
| Not possible now | 2 |

## Order of work

1. **Written, waiting for one build and a test**: everything marked "Written, not built". None of it has run yet.
2. **Next, inside existing pages**: more gestures between apps, more formats in the converter.
3. **Needs a look at the hardware or a package first**: private DNS (no resolver installed), external display, vibration patterns, touch sensitivity, audio per app.
4. **Big pieces**: Private Space, a size for each app.

Each group must not add work while the screen is off or idle.

## Home and launcher (1 to 20)

| # | Idea | Status | Note |
|---|---|---|---|
| 1 | Adaptive Home Layout | Partly | portrait, landscape and phone layouts |
| 2 | Contextual Dock | Written, not built | the apps usual at this time of day |
| 3 | Dynamic App Groups | Partly | App Library categories |
| 4 | Expandable Dock | Written, not built | a second row behind a handle, three sizes |
| 5 | Smart App Preview | Missing | needs live pictures of apps in memory: 2 GB is short |
| 6 | Infinite Home Canvas | Partly | pages, not a free canvas |
| 7 | Floating Quick Actions | Partly | long-press menu |
| 8 | Hidden Workspace | Written, not built | hidden apps on their own page, behind the PIN |
| 9 | Interactive Wallpaper Depth | In the code |  |
| 10 | Focus-Based Home | Written, not built | only the Dock during a focus session |
| 11 | Custom Icon Packs | In the code |  |
| 12 | Icon Shape Editor | In the code |  |
| 13 | Adaptive Icon Grid | In the code |  |
| 14 | Folder Appearance Editor | Written, not built | name and colour |
| 15 | Folder Color Identity | Written, not built |  |
| 16 | Custom App Drawer | In the code | App Library |
| 17 | Alphabetical App Index | Written, not built | strip of letters |
| 18 | App Hide Rules | Written, not built |  |
| 19 | Per-App Icon Customization | Written, not built | colour and picture |
| 20 | Launcher Backup & Restore | In the code | inside Backup |

## Multitasking and desktop (21 to 40)

| # | Idea | Status | Note |
|---|---|---|---|
| 21 | App Pair Memory | Written, not built | saved from Split View |
| 22 | Smart Split Suggestions | Written, not built | your pairs, then the apps opened lately |
| 23 | Floating Mini Apps | Partly | Slide Over |
| 24 | Edge Window Snap | In the code |  |
| 25 | Window Focus Mode | Written, not built | darkens the windows behind |
| 26 | Workspace Switching | In the code | 2 to 4 desktops |
| 27 | App Handoff Animation | Partly |  |
| 28 | Quick Window Restore | Written, not built | reopens the last closed window; desktop mode |
| 29 | Smart Window Sizing | Written, not built | a window opens where it was last closed; desktop mode |
| 30 | Multi-App Task Cards | Partly |  |
| 31 | Desktop Mode | In the code |  |
| 32 | Taskbar Customization | Partly | Dock contents |
| 33 | Desktop Shortcuts | Partly |  |
| 34 | Desktop Context Menus | In the code |  |
| 35 | Window Resize | In the code |  |
| 36 | Minimize & Maximize | In the code |  |
| 37 | Multi-Desktop | In the code |  |
| 38 | External Display Layout | Missing | needs a check of the USB port's video output |
| 39 | Keyboard Shortcuts | In the code |  |
| 40 | Mouse Pointer Customization | Written, not built | three sizes, after the interface restarts |

## Gestures (41 to 60)

| # | Idea | Status | Note |
|---|---|---|---|
| 41 | Gesture Shortcuts Studio | Written, not built | taps, holds, edges, three fingers, power key |
| 42 | Back Gesture Preview | Written, not built |  |
| 43 | Edge Command Zones | Written, not built | upper part of each edge |
| 44 | Three-Finger Commands | Written, not built | up, down and tap |
| 45 | Drag-to-Action | Partly | held files dropped on a folder (written, not built); not between apps |
| 46 | Universal Selection | Missing | NOXEN cannot select inside Linux and Android apps |
| 47 | Gesture Conflict Manager | Written, not built | lists choices that clash |
| 48 | Haptic Language | Partly | strength can be chosen; the SM-T585 motor has to be checked |
| 49 | Quick Undo | Written, not built | deleted files, hidden app, app pair, cleared notifications |
| 50 | Command Palette | Written, not built |  |
| 51 | Double Tap to Sleep | Written, not built | choose it in Gestures |
| 52 | Three-Finger Screenshot | Written, not built | choose it in Gestures |
| 53 | Swipe to Switch Apps | Written, not built | "Previous app" on any gesture |
| 54 | Edge Swipe Shortcuts | Written, not built |  |
| 55 | Custom Long Press | Written, not built | length, and what an empty spot does |
| 56 | Touch Sensitivity Profiles | Missing | needs a look at the touch driver |
| 57 | Touch Target Intelligence | Written, not built | larger areas for switches and round buttons, off at first |
| 58 | Drag-and-Drop Anywhere | Partly |  |
| 59 | Gesture Profiles | Written, not built | three ready sets, and one per Space |
| 60 | Reachability | Written, not built |  |

## Notifications and quick settings (61 to 80)

| # | Idea | Status | Note |
|---|---|---|---|
| 61 | Notification Timeline | Written, not built | Notification history |
| 62 | Notification Bundles | Written, not built | each app's notifications side by side, not folded into one |
| 63 | Quiet Delivery | Written, not built | Quiet hours |
| 64 | Snooze Presets | Written, not built | 10 minutes, 1 hour, tomorrow |
| 65 | Notification History Search | Written, not built | through the command search |
| 66 | Smart Quick Settings | Partly |  |
| 67 | Per-App Sound | Written, not built | NOXEN apps, not Android |
| 68 | Privacy Blur | Partly | hide on the lock screen |
| 69 | Toggle Confirmation | Written, not built | a second tap for the radios, in Control Center |
| 70 | Action Center | In the code |  |
| 71 | QS Grid Editor | In the code |  |
| 72 | Custom Tiles | Written, not built | choose, order, and seven actions as tiles |
| 73 | Brightness Slider Position | Written, not built | above the switches, tablet upright |
| 74 | Volume Panel Customization | Written, not built | left or right side |
| 75 | Network Speed Indicator | In the code |  |
| 76 | RAM Indicator | In the code |  |
| 77 | Battery Icon Styles | Written, not built | bar, number inside, number only |
| 78 | Clock Position | Written, not built | left or right |
| 79 | Status Bar Customization | In the code |  |
| 80 | Adaptive Status Bar | Written, not built | colour follows the content; icons to leave out |

## Visual (81 to 100)

| # | Idea | Status | Note |
|---|---|---|---|
| 81 | Signature Transitions | Partly |  |
| 82 | Motion Continuity | In the code | app opening and recents |
| 83 | Depth Layers | In the code |  |
| 84 | Adaptive Blur | Partly |  |
| 85 | Dynamic Accent | In the code |  |
| 86 | Typography Scaling | In the code |  |
| 87 | Optical Alignment | Partly |  |
| 88 | Adaptive Corner Radius | Partly |  |
| 89 | Micro-Interactions | In the code |  |
| 90 | Reduced Motion | In the code |  |
| 91 | System Fonts | In the code |  |
| 92 | Accent Colors | In the code |  |
| 93 | Animation Scale | Written, not built | fast, normal, slow |
| 94 | Window Transition Customizer | Written, not built | desktop windows: four ways |
| 95 | App Opening Animation | In the code |  |
| 96 | Charging Animation | In the code |  |
| 97 | Boot Animation | Partly | fixed |
| 98 | Boot Sound | Written, not built |  |
| 99 | Edge Lighting | Written, not built |  |
| 100 | Effects Kill Switch | In the code |  |

## Built-in apps (101 to 125)

| # | Idea | Status | Note |
|---|---|---|---|
| 101 | NOXEN Hub | Partly | Settings, Care |
| 102 | NOXEN Studio | Written, not built |  |
| 103 | Terminal | In the code |  |
| 104 | Monitor | In the code |  |
| 105 | Cleaner | Written, not built | memory, and storage in Studio |
| 106 | Backup | In the code |  |
| 107 | Restore | In the code |  |
| 108 | Gallery | Partly | inside Camera and Files |
| 109 | Notes | In the code |  |
| 110 | Calendar | In the code |  |
| 111 | Clock | In the code |  |
| 112 | Weather | In the code |  |
| 113 | Recorder | Store app | Recorder |
| 114 | Scanner | Partly | written, not built: cleans one photographed page and saves a PDF; no edge detection |
| 115 | Calculator | Written, not built | scientific keys |
| 116 | Reader | Store app | Document Viewer |
| 117 | Music | In the code |  |
| 118 | Video | Partly | media player, Showtime in the Store |
| 119 | Share | In the code |  |
| 120 | Contacts | Store app | Contacts |
| 121 | Tasks | Store app | Errands; checklists in Notes |
| 122 | Dictionary | Built on the PC | English and Arabic, FreeDict (GPL 2 or later) |
| 123 | Translate | Store app | Dialect |
| 124 | Archive | Store app | Archive Manager |
| 125 | App Manager | In the code |  |

## Creative and productivity (126 to 150)

| # | Idea | Status | Note |
|---|---|---|---|
| 126 | Canvas | Store app | Drawing |
| 127 | Color Lab | Store app | Color Picker |
| 128 | Font Studio | Store app | Font Manager |
| 129 | Screenshot Editor | Written, not built |  |
| 130 | Moodboard | Written, not built | pictures on a board |
| 131 | Whiteboard | Store app | Rnote |
| 132 | Mindmap | Written, not built |  |
| 133 | Markdown Editor | Store app | Apostrophe |
| 134 | Code Editor | In the code |  |
| 135 | HTML Preview | Partly | open the file in Browser |
| 136 | Design Assets | Partly | written, not built: a colour palette only |
| 137 | QR Studio | Store app | Decoder |
| 138 | Presentation Remote | Missing | needs the tablet to act as a Bluetooth keyboard: kernel check first |
| 139 | Document Studio | Partly | previews |
| 140 | Focus Timer | In the code | Focus session |
| 141 | Clipboard Studio | Written, not built | the last twenty texts, until a restart; the shelf keeps more |
| 142 | Palette from Wallpaper | In the code |  |
| 143 | Image Converter | Written, not built | PNG, JPEG, WebP, PDF |
| 144 | Image Compressor | Store app | Curtail |
| 145 | Metadata Viewer | Store app | Metadata Cleaner |
| 146 | Pixel Ruler | Written, not built |  |
| 147 | Screen Recorder Editor | Missing | Kooha records only; cutting video is heavy here |
| 148 | Flowchart | Written, not built | simple shapes |
| 149 | PDF Tools | Store app | PDF Arranger |
| 150 | Project Board | Store app | Planify |

## Files (151 to 160)

| # | Idea | Status | Note |
|---|---|---|---|
| 151 | Visual Browser | Partly | thumbnails |
| 152 | Smart Categories | In the code |  |
| 153 | Recent Timeline | Partly | written, not built: recent files in the command search |
| 154 | Preview Drawer | Partly | full preview page |
| 155 | Quick Conversion | Partly | written, not built: pictures only, in Studio |
| 156 | Multi-Select Bar | In the code |  |
| 157 | File Activity History | Written, not built | until a restart |
| 158 | Storage Visualization | In the code |  |
| 159 | Temporary Folder | Written, not built | 7 days |
| 160 | Drag-and-Drop File Actions | Written, not built | move files onto a folder of the list |

## Advanced Lab and mods (161 to 180)

| # | Idea | Status | Note |
|---|---|---|---|
| 161 | Advanced Restart Menu | Partly | restart of the interface alone added (written, not built) |
| 162 | Navigation Bar Editor | Partly | three styles; swapped keys (written, not built) |
| 163 | Power Menu | In the code |  |
| 164 | Lock Clock Styles | In the code |  |
| 165 | Lock Shortcuts | In the code |  |
| 166 | Timeout Presets | In the code |  |
| 167 | Advanced Screenshots | Partly | whole screen, or after 5 seconds; the editor crops it (written, not built); no long pages |
| 168 | Per-App DPI | Missing | the interface has one scale for all apps |
| 169 | Display Scaling | Written, not built | five sizes |
| 170 | Resolution Profiles | Missing | the screen has one resolution |
| 171 | Color Temperature Scheduler | Written, not built | three colours, growing over the first hour of the schedule |
| 172 | Saturation | Not possible now | no colour filter in the display driver |
| 173 | Grayscale | Not possible now | no colour filter in the display driver |
| 174 | Extra Dim | In the code |  |
| 175 | Reading Mode | Partly | in Browser |
| 176 | High Contrast | In the code |  |
| 177 | Wallpaper Rotation | Written, not built | a new one every day |
| 178 | Lock Depth Effect | In the code |  |
| 179 | Blur Intensity | Written, not built | three strengths |
| 180 | Ambient Clock | Partly | night clock |

## Performance and kernel (181 to 200)

| # | Idea | Status | Note |
|---|---|---|---|
| 181 | Performance Profiles | In the code |  |
| 182 | App Launch Optimization | Partly |  |
| 183 | Background Limits | Written, not built | close an app when you leave it |
| 184 | Per-App Battery Rules | Partly | written, not built: close when left; standby was there |
| 185 | Idle Optimization | In the code |  |
| 186 | Boot Optimization | Partly |  |
| 187 | Animation Performance Mode | In the code |  |
| 188 | RAM Pressure Monitor | In the code |  |
| 189 | Memory History | In the code |  |
| 190 | Cache Dashboard | Written, not built |  |
| 191 | Thermal Profiles | Partly | automatic; can start earlier (written, not built) |
| 192 | Governor | In the code |  |
| 193 | I/O Scheduler | In the code |  |
| 194 | ZRAM | In the code |  |
| 195 | Low Memory Mode | Partly | Ultra Lite |
| 196 | Standby Rules | Written, not built | when Android closes, and how long after the screen turns off |
| 197 | Scheduled Performance Modes | Written, not built | Battery Saver by the clock |
| 198 | Boot Time Tracker | Written, not built | the last ten starts |
| 199 | App Cold-Start Tracker | Written, not built | outside apps only |
| 200 | Wakeup Monitor | Written, not built |  |

## Hardware and connectivity (201 to 220)

| # | Idea | Status | Note |
|---|---|---|---|
| 201 | Wi-Fi Priority | Written, not built | one first network |
| 202 | Wi-Fi Signal History | Written, not built | the last hour |
| 203 | Hotspot | Partly | shown as unavailable with its reason |
| 204 | Bluetooth Profiles | Partly |  |
| 205 | Bluetooth Battery | Written, not built | when the device tells it |
| 206 | USB Modes | Partly | file transfer |
| 207 | OTG Access | Partly | USB devices are listed |
| 208 | External Storage | In the code | SD cards |
| 209 | Audio Output Switcher | Partly |  |
| 210 | Per-App Audio Routing | Missing | needs a sound server; the tablet plays straight to ALSA |
| 211 | Microphone Privacy | Partly | per app; one switch for NOXEN and Linux apps (written, not built), not Android |
| 212 | Camera Privacy | Partly | per app; one switch for NOXEN and Linux apps (written, not built), not Android |
| 213 | Sensor Privacy | Partly | camera and microphone only |
| 214 | Hardware Key Remapping | Partly | power twice, volume keys, swapped keys (written, not built) |
| 215 | Power Button Actions | Written, not built | double press runs an app or an action |
| 216 | Volume Button Actions | Written, not built | volume, brightness or songs |
| 217 | Headphone Actions | Partly | written, not built: a headset plugged in before the interface starts |
| 218 | Keyboard Profiles | Partly |  |
| 219 | Touchscreen Diagnostics | Written, not built |  |
| 220 | Hardware Wizard | Partly | status page |

## Privacy and security (221 to 240)

| # | Idea | Status | Note |
|---|---|---|---|
| 221 | App Lock | Written, not built |  |
| 222 | Private Space | Missing | needs a second user account; hidden apps and private files cover a part |
| 223 | Hidden Notifications | In the code |  |
| 224 | Permission Timeline | Partly | written, not built: camera and microphone, not Android; until a restart |
| 225 | Clipboard Auto-Clear | Written, not built |  |
| 226 | Secure Folder Shortcuts | Written, not built | Private files as a gesture or the power key |
| 227 | Guest Mode | Partly | kids mode limits the apps; no separate data |
| 228 | Kids Mode | Written, not built |  |
| 229 | Install Protection | Partly | installing from files can be turned off |
| 230 | Unknown Sources | Partly |  |
| 231 | USB Debugging Timeout | Written, not built | the USB repair access closes after a day |
| 232 | Privacy Dashboard | Partly | per-app access and protection status |
| 233 | App Network Control | In the code | NOXEN's own apps |
| 234 | Private DNS | Missing | no resolver for it is installed |
| 235 | Tracker Blocking | Partly | in Browser |
| 236 | File Vault | Written, not built | files of 48 MB at most |
| 237 | Secure Screenshots | Written, not built | locked apps are left out of recents only |
| 238 | Auto Lock | In the code |  |
| 239 | Emergency Info | Written, not built |  |
| 240 | System Integrity Checker | Written, not built |  |

## Signature (241 to 250)

| # | Idea | Status | Note |
|---|---|---|---|
| 241 | Command Center | Written, not built |  |
| 242 | Spaces | Written, not built | four Spaces |
| 243 | Flow | Written, not built | five rules |
| 244 | Shelf | Written, not built |  |
| 245 | Recall | Partly | written, not built: search over copied texts, files and past notifications |
| 246 | Focus Sessions | Written, not built | five lengths, minutes of the day, a quiet home |
| 247 | Ambient Screen | Partly | night clock |
| 248 | Quick Share Board | Partly |  |
| 249 | Visual Search | Missing | needs a recognition model: too heavy here |
| 250 | Signature Interaction | Partly | Live pill |
