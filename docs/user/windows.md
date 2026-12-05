# Debussy on Windows

The rest of this guide is for macOS and Windows alike. This page has what is different on Windows.

Support for Windows is new. Keep copies of projects you care about.

## Installing

Debussy needs Windows 10 version 22H2, or Windows 11, on a PC with an Intel or AMD (x86-64) processor.
There is nothing else to install first. To see your version, open **Settings > System > About**.

1. Download `Debussy-<version>-windows-x86_64.zip` from the
   [releases page](https://github.com/cparo/debussy/releases).
2. Right-click the zip, choose **Extract All…**, and move the `Debussy` folder in it wherever you keep
   programs.
3. Open `debussy.exe`. There is no installer. For the Start menu, right-click the file and choose
   **Pin to Start**.

The program is not signed, so the first time Windows may show **Windows protected your PC**. Click
**More info**, then **Run anyway**. Do that only for a zip you downloaded from the page above.

On Windows 11, **Smart App Control** may block Debussy without offering **Run anyway**. Windows has no
way to allow a single program there; you would have to turn it off for all of them, in **Windows
Security > App & browser control**. That makes your PC less safe, and we do not recommend it just for
Debussy.

To update, close Debussy and replace the folder with the new one. To remove Debussy, delete the folder. Your
projects are not in it. Its settings are in `%LOCALAPPDATA%\Debussy`.

**Windows N editions** (sold in Europe without media software) need Microsoft's **Media Feature Pack** to
import MP3, AAC and FLAC and to export AAC and FLAC. Search Settings for **Optional features**, add it
there, and restart the PC. Without it Debussy works with WAV files only, and the Export dialog says so.

## Projects

On Windows a project is an ordinary folder whose name ends in `.debussy`. Projects go in `Debussy` in your
Music folder unless you pick another place.

- Move, copy or rename the whole folder, with the project closed. Do not change what is inside.
- The start screen and **Open…** have two buttons in place of **Browse…**:
  - **Open folder…** opens a project. Choose the `.debussy` folder itself and not one inside it.
  - **Open archive…** opens a `.zip` made with **Share/Archive…**. Debussy copies the project into
    `Music\Debussy` and opens the copy.
- Double-clicking a project opens its folder, not Debussy.
- If you type an existing project's name when saving, Windows goes into that project's folder instead of
  asking whether to replace it. Debussy does not save there. Go back up a folder and choose another
  name.

## Keys

Where this guide says **⌘**, press **Ctrl**. Where it says **⌥** (Option), press **Alt**.

| Keys | What they do |
|---|---|
| **Ctrl+N**, **Ctrl+O** | New project, open a project |
| **Ctrl+X**, **Ctrl+C**, **Ctrl+V** | Cut, copy, paste |
| **Ctrl+Z** | Undo |
| **Ctrl+Shift+Z** | Redo (**Ctrl+Y** does nothing) |

## Playing

Click the headphones-and-microphone button at the bottom left and pick a device. Until you do, Debussy
uses Windows' default output. If you then change the default, playback pauses and moves to the new one.

If the device is set to another sample rate than the project's, Windows converts the sound. Debussy says so
when the device starts to be used, and the device list shows **converted to** and the rate. To avoid that,
change the rate in the Control Panel, under **Sound > Playback >** the device **> Properties > Advanced**.

Debussy shares the device with other programs, and uses the delay Windows sets for that, about 10 ms on
most devices.

## Recording

The device list shows an output together with an input of the same hardware, such as **Speakers (Scarlett
2i2 USB) + Analogue 1 + 2**, once for each input it has. Pick the entry with the input you want. A device
listed without a **+** plays but cannot record. An input without an output on the same hardware cannot be used yet,
as with some USB microphones and some laptops' own ([#258](https://github.com/cparo/debussy/issues/258)).

Two settings in Windows must be right:

- **Sample rate:** an input records only at the rate it is set to in Windows. If that is not the
  project's, Debussy says both. Change it in the Control Panel, under **Sound > Recording >** the
  input **> Properties > Advanced**.
- **Microphone access:** in Settings, under **Privacy & security > Microphone** (on Windows 10,
  **Privacy > Microphone**), turn it on, also for desktop apps. Windows counts every audio input as a
  microphone.

After changing either, click **Arm** off and on again. Playback goes on in the meantime.

**Monitor** plays your input back through Debussy, a little late. If your interface has direct monitoring
(a switch or a knob, or a setting in its own software), use that and leave **Monitor** off. You then hear
yourself without the delay, but also without Debussy's effects.

## MIDI

Some MIDI devices work with one program at a time. If another program has yours, Debussy says so; close
that program and Debussy connects by itself.

Windows has a simple synth of its own, **Microsoft GS Wavetable Synth**, which may be listed under **MIDI
Out** beside your hardware. A new **MIDI Out** on the board starts with the first port in the list, which may
be that one, so check the port if your synth stays silent.

## Exporting

- **AAC** is offered at 96, 128, 160 and 192 kbit/s (192 unless you choose another). A project at 88.2 kHz is
  exported at 44.1 kHz, and one at 96 kHz at 48 kHz.
- **MP3** cannot be exported on Windows yet ([#242](https://github.com/cparo/debussy/issues/242)), even with LAME
  installed. Importing it works.

## The command line

The commands in this guide work on Windows with `debussy.exe` in place of `target/release/debussy`. Open
Command Prompt or PowerShell in the `Debussy` folder first:

```bat
.\debussy.exe MySong.debussy --import guitar.wav --export mix.wav
```

Typed like that, the prompt comes back before Debussy has finished, and what Debussy prints appears after it.
To wait for it and get its exit code, which is 0 if all went well:

- **Command Prompt:**

  ```bat
  start /wait debussy.exe MySong.debussy --export mix.wav
  echo %errorlevel%
  ```

- **PowerShell:**

  ```powershell
  $run = Start-Process .\debussy.exe 'MySong.debussy --export mix.wav' -Wait -NoNewWindow -PassThru
  $run.ExitCode
  ```

- **Batch files** (`.bat`) wait by themselves.

Archives (`.zip`) open only from the window, not from the command line.
