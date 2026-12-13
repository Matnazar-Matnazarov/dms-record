# dms-record

A screen recorder in the bar of [DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell). It drives [`wf-recorder`](https://github.com/ammen99/wf-recorder) and adds audio handling, a countdown and a live timer.

<p align="center"><img src="docs/popout.png" width="400" alt="Record panel with area, sound, quality, frame rate and countdown"></p>

## Features

- **Area:** the whole screen or a region you drag with `slurp`.
- **Sound:** none, system sound, microphone, or **both mixed**, with a separate volume for each in the settings. Mixed sound is recorded by ffmpeg next to the video and muxed when you stop, so one source goes straight to the video and two sources stay in balance.
- **Quality** low, medium or high, **30 or 60 fps**, and a **countdown** of 3 or 5 seconds.
- **Codec and file:** H.264, H.265 or VP9, in MP4, MKV or WebM. Software H.265 uses the fastest preset so it keeps up with the screen; files are larger than a slow encode would make. An optional VAAPI encoder keeps the CPU free if your GPU supports it.
- **Live timer in the bar.** The pill shows a pulsing dot and the elapsed time. Click it again to stop.
- **A notification** when the file is saved, with Open and Open Folder.
- **Recent recordings** in the panel. Click plays, right click moves to trash.
- **Bindable from a key.** `dms-record toggle --audio both` starts or stops.

## Install

```sh
sudo pacman -S wf-recorder              # or your distro's package; ffmpeg is needed for mixed sound
git clone https://github.com/Matnazar-Matnazarov/dms-record ~/.config/dms/plugins/dmsRecord
~/.config/dms/plugins/dmsRecord/install.sh
dms ipc call plugin-scan scan && dms ipc call plugins enable dmsRecord
```

Add **Record** to a bar in **Settings → Widgets**. If `wf-recorder` is missing, the panel says so.

## Helper

```
dms-record start|stop|toggle|status|devices|list
  start [--area region|screen|output:NAME] [--audio none|system|mic|both] [--fps N]
        [--quality low|medium|high] [--codec h264|h265|vp9] [--encoder software|vaapi]
        [--container mp4|mkv|webm] [--mic-gain G] [--system-gain G] [--countdown S] [--dir D]
```

State lives in a small file under `$XDG_RUNTIME_DIR`; there is no daemon (about 450 KB).

```sh
cd helper && cargo test          # unit tests
tests/integration.sh             # start, stop, toggle and list against a fake recorder
```

The integration test checks the helper's logic without recording anything. Recording itself is `wf-recorder`'s job.

MIT © Matnazar Matnazarov
