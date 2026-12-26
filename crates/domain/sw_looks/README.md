# sw_looks

The looks of the open projects at work (SCR-12): scripts that show the items of tracks.

Layer `domain`. `sw_commands` tells it which script is chosen for which track, and gives the timeline what it answers. A lane
asks for items in batches and never waits: a look runs on a thread of its own, its script in a process of its own. Answers are
kept until the text of the script changes. A look that nobody asks for a while ends, and starts again when it is asked.
