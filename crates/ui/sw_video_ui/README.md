# sw_video_ui

The person's side of a film (PLAT-82): the Video tool with its menu and the microphone, the outline around what is filmed,
the chip with the time and the stop button, the note of a clip that is ready, and the question of an agent that wants the
person's voice.

The crate draws what it is given and answers what the person did; the app calls the commands of `picture.video` for it, as
an agent does. The microphone is off each time the menu opens. Only its switch opens a card, and a switch that goes off, a
closed menu or another card closes it. Layer `ui`; the model is `sw_video`.
