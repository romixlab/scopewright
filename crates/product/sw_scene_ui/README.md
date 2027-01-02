# sw_scene_ui

What the windows of the app show now, and what is made of it: the pictures an agent asks for (AI-33), the films of the
screen and of recorded time (PLAT-82, PLAT-83), and what each tile tells of itself to an area drawn over it (AI-37).

Each window of the app runs on a thread of its own and tells the others of its tiles at the end of its frame
(`scene`). A picture or a film finds its subject there and is cut out of the window's own frames, with what the one
who looks may not see blanked. For an SVG (FILE-41) the shapes of such a frame are written in place of its pixels. A
view no window shows is drawn off screen. On the web there are no films and no views off screen: each ask is answered
with that.

The app calls the functions in each frame of its windows and gives the session's commands the photographer and the
videographer. Layer `product`; the files of films are `sw_video`'s, and the tool, the chips and the notes of a film are
`sw_video_ui`'s.
