# sw_actors

Actors and their policies by effect: ask, allow or refuse, grants per device, approvals, full auto, the stop switch.

Layer `domain`. `Actors` knows which actor is on each connection and rules on each call the gate brings it:

- The policy decides per effect: the first rule that matches the actor, the device and the effect. The call
  takes the strictest decision over its effects. An effect that no rule matches is refused.
- An empty effect set, or bits this build does not know, count as destructive.
- An asked call runs at once when a grant covers its actor, its device and every effect that asked.
- Otherwise it waits on an approval until a person answers, the wait runs out (five minutes by default) or the
  caller gives up.
- A stopped agent may only read.
- `confine` keeps an agent's file paths inside the app's folders, unless its `Reach` lets it read or write
  anywhere: by default it reads anywhere and writes inside.

`Actors::follow` tells one follower what moved: the actors or the policy, the grants, an approval.

The crate holds no clock and no transport: each call takes the caller's connection and the session time.
