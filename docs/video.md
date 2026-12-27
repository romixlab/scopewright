# Making a video of the app

Scopewright can make a video of what it shows. This page is for anybody who wants to send a measurement to a colleague, put
it into a report, or keep a record of a test. It explains the two ways to make a video, where the file goes, and what other
programs accept it.

There are two ways:

- **A recording of the screen** films a tile, an area, or the whole window while you work. It shows what you do.
- **A drawn video** shows a stretch of recorded data, such as two seconds of an XY view. The app draws each frame at its
  exact time, away from the screen. The result is smooth even on a slow PC, and you can go on working meanwhile.

The red button of the timeline is a different thing: it records data from devices, not video.

Only the desktop app makes videos. The version that runs in a browser shows the same controls switched off.

## Filming a tile, an area, or the window

1. Click the film camera, the last of the tools in the bottom bar.
2. Choose what to film:
   - Click a tile to film that tile. It lights up under the pointer first.
   - Click the head of a lane to film that lane.
   - Drag a rectangle to film the area inside it.
   - Open the small menu of the tool and choose **This window** to film all of the window. This choice is off while the
     microphone is on: a video of the whole window cannot have your voice.
3. Work as usual. A thin outline stands around what is filmed, and the bottom bar shows the time and the size of the file.
4. Click the stop button in the bottom bar.

If you have already drawn an area or selected a stretch of a timeline, its menu has the entry **Record video** too.

The menu of the tool also sets the number of frames per second, whether the mouse pointer is visible, and whether the video
has the sound that plays on the timeline. That sound comes from the recorded data. Sounds of other programs on the PC are
never in the video.

A video has no maximum duration in practice: it can hold 8,388,608 frames, which is 38 hours at 60 frames per second.

Two recordings of the screen can run at the same time. While one of yours runs, the film camera stops it. To start a second
one, use the entry **Record video** in the menu of an area.

When a filmed tile is hidden behind another tab, the recording pauses, and it continues when the tile is visible again. The
pause is not in the video. The recording ends by itself when the tile or its project closes, or when the window has drawn
nothing for a minute. The video up to that point is kept.

If the PC is too slow to keep up, the app leaves out frames and tells you how many. The video still runs at the true speed.

## Adding your voice

The microphone is off at the start of every recording. To use it, open the menu of the video tool, switch on **Microphone**,
and choose the sound card. The app listens to the card only from this moment, and shows its level so that you can test it
before you start. Click the microphone in the bottom bar to mute your voice while you film.

Wear headphones if the data's sound plays at the same time. Otherwise the microphone picks up the loudspeaker.

A video with both sounds has three sound tracks: first the mix of both, then the data alone, then your voice alone. Players
play the first one. A video editor can use the other two separately.

## Drawing a video of a lane or an XY view

1. Open the menu of the lane or the XY view, and choose **Export…**.
2. Choose **Video** as the kind.
3. Choose the span, as for any other export.
4. Set the size, the frames per second, the speed, and the sound.
5. Click **Export**.

An XY view of a sound changes 60 times per second, so choose 60 frames per second for it. At a lower rate you miss some of
its movement.

The speed goes from 1,000 times slower to 1,000 times faster than the recording. For example, at a speed of 1/100, a pulse
of 20 ms takes 2 s in the video. A video has a sound only at the speed of the recording.

For a lane you also choose what moves. Either the lane shows the whole span and the playhead moves over it, or the view
follows the playhead and shows a shorter time at once.

The app draws one video at a time, and up to four more wait. You can close the export window while it draws. If you stop the
job, no file is left.

## Where the files are

Each video is a file in the folder `Scopewright/videos` in your home folder, beside the folder `projects`. The name consists
of what was filmed, the date, and the time in UTC, such as `Timeline 26dec2026 14-03-22 UTC.mp4`. The app never replaces an
existing file.

At the end of a recording, a notice offers to play the video, to show it in its folder, to copy it for sending, or to delete
it. Deleted videos go to the trash.

Your own videos stay until you delete them. Videos that an agent made are in the folder `videos/agents`. When the app
closes, it removes those that nobody saved or clicked and whose path nobody asked for. To keep one, click the line about it
in the bottom bar. After a crash of the app, the videos of agents stay in the folder.

## Playing and sending a video

Every video is an MP4 file with H.264 pictures and AAC sound. All [current browsers](https://caniuse.com/mpeg4) play this
combination, on phones too.

Programs that send files have limits on the size. The table shows the limits as of December 2026.

| Where you send it | Largest video | Also important |
|---|---|---|
| [GitHub](https://docs.github.com/en/get-started/writing-on-github/working-with-advanced-formatting/attaching-files), repository on a free plan | 10 MB | GitHub recommends H.264 |
| GitHub, repository on a paid plan | 100 MB | Over 10 MB, you must be a member, a collaborator, or on a paid plan yourself |
| [WhatsApp](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/video-messages), business interface | 16 MB | One sound track at most |
| [Discord](https://support.discord.com/hc/en-us/articles/25444343291031-File-Attachments-FAQ), without a subscription | 20 MB | |

A video with your voice and the data's sound has three sound tracks, and some programs refuse that. **Copy for sending**
writes a second file with the mix alone. The pictures are the same.

To make a smaller file, film a tile instead of the window, choose fewer frames per second, or film for a shorter time. A
picture that stands still takes very little room.

## Why thin coloured lines look paler

H.264 stores colour at half the resolution of brightness. A coloured line one pixel wide therefore becomes paler, although
it stays just as visible. A drawn video avoids this at a scale of 200 %, which is the default: each line is then twice as
wide in pixels. A recording of the screen has the resolution of the screen.

## What a video never shows

- Password fields are blank in every frame. If the app cannot tell where the fields are in a frame, it leaves out the frame.
- In a video of a tile, whatever floats over the tile is blank.
- An agent films only what it is allowed to take a picture of. If a terminal of somebody else opens in an area that an agent
  films, the terminal is blank.

A video of the whole window shows everything else in the window, including terminals. Look at it before you send it.

## When an agent films

An agent can film the tiles of open projects and its own terminal, and it can draw videos of recorded data. While it films
the screen, the bottom bar shows its name, and you can stop it there at any time.

The app asks you each time before an agent films the whole window, another terminal, or a tile that belongs to no project.
It also asks each time before an agent uses the microphone. You then choose the sound card, or answer that the video has no
voice.

An agent sees only the videos it made itself, never yours.

## When the disk is full or the app stops

When less than 10 GB is left on the disk, the app asks whether the video may go on. A recording of the screen continues
while the question is open, and a drawn video waits. The setting `data.keep_free` changes the 10 GB. When only 1 GB is left,
a recording ends and is kept, and a drawn video is given up.

The app writes a recording to the disk second by second. If the app or the PC stops suddenly, the next start of the app
repairs the file, unless the app starts again within 3 seconds. The video then has every full second up to that moment. If it had three sound tracks, only the mix is left.
