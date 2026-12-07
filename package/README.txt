larp (release build) for GTA VI, Xbox Series files.

1. configure.cmd   once: asks for the game's folder (the one with game_scarlett_master.exe).
                   Run it again to change it.
2. launcher.cmd    a window with three tabs: Settings (console, frame rate, mouse and keyboard,
                   Anti-Lag 2), Troubleshooting (only when something goes wrong) and Controls
                   (the keys of bindings.ini). Then Start game. It writes options.ini.
   series-x.cmd    starts the game without the window; it sees an Xbox Series X.
   series-s.cmd    the same, as an Xbox Series S.
                   Either keeps the intro video with -Intro: series-x.cmd -Intro

options.ini        the frame-rate cap and the game's budget for streamed textures (lower it for a
                   card whose memory fills); read at each launch, the file explains each line.

Gamepads: Xbox pads, and DualShock 4 and DualSense pads over USB or Bluetooth.

In the game: F9 shows the performance panel (frame rate and time, memory); F10 the settings menu:
the upscaler (DLSS or FSR) with its mode and sharpening, frame generation (by DLSS or FSR),
Reflex and AMD Anti-Lag 2, kept for the next launch.
Intel XeSS frame generation is chosen in the launcher (Settings, Frame generation); its first start
downloads Intel's XeSS SDK once (77 MB) into bin\xess.

What runs write stays here: cache\ (translated shaders, made during the first runs, so the first
loads are slow), data\ (the game's saves and settings), logs\play.log. To hand on a problem:
logs\play.log. bin\ is the program; BUILD.txt says which build it is.

To update: unpack the new package into a new folder and move data\ (and cache\, game-dir.txt) over;
options.ini comes with the package, so set your values again.

Needs Windows 10/11 x64 and an NVIDIA or AMD card with a current driver. DLSS needs an NVIDIA card;
on an AMD card the upscaler is FSR. AMD: the first start after an update translates every shader
again (about 5 minutes on an RX 7800 XT, longer on RX 6000, once).

This build (github.com/iceboerg00/larp-amd)
- AMD Radeon: a fixed descriptor heap (no black picture), compute programs a 64-lane card
  refused translated as for 32-lane waves (faces, water), BVH builder fences, and the crash fix
  for RX 6000 (RDNA 2) "device removed" in the world (heap_first_lane, on for RX 6000).
- options.ini (or launcher.cmd): wave_lanes, darner_mouse (Darner's 1:1 mouse camera, keys in
  bindings.ini), gpu_debug, fsr_fg_version, heap_first_lane. F10: Borderless fullscreen. English
  unless another language is picked in F10. logs\system.log names your card, driver and Windows.
- Use the whole package: bin\larp.exe goes with the bin\shader-replace of the same package.
