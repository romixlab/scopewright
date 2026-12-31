# sw_capture_helper

The program `scopewright-capture` records the traffic of network cards and USB buses on Linux and writes it to a pipe.

Linux lets only a privileged program read all traffic of a computer. Scopewright never runs with such rights. This helper has them instead, and it is small enough to review in one sitting. It opens the sources, gives up every right, and then only reads packets and writes them out.

## What the helper accepts

The helper takes a closed list of arguments, which [`sw_os_traffic`](../../foundation/sw_os_traffic) writes and checks. Anything else ends it with exit code 2.

| Argument | Meaning |
|---|---|
| `--card NAME` | A network card. You can repeat it, up to 16 sources in total |
| `--usb NUMBER` | A USB bus of `usbmon`; 0 is all buses. You can repeat it |
| `--snap BYTES` | The number of bytes kept of each packet |
| `--buffer BYTES` | The kernel memory that holds packets until they are read |
| `--filter STEPS` | A capture filter as numbers, for the kernel to check and run |
| `--times kernel` or `card` | The clock that gives the times |
| `--reach own` or `all` | With `all`, packets for other computers are taken too (promiscuous mode) |

The output has to be a pipe. It carries a pcapng file, so [`sw_pcap`](../../domain/sw_pcap) reads a live capture as it reads a file. The helper stops when its input ends or its output is no longer read.

## What it can do after the start

The helper opens its sources first. Before it reads the first packet, it does the following:

1. It returns to the user who started it.
2. It drops all capabilities, and it can never gain new ones.
3. It installs a system call filter (seccomp). The filter allows reading, waiting, and writing to the output. Any other call ends the program.

A packet that exploits a fault in the helper therefore reaches a process without rights.

## Two ways to give it the right

An administrator chooses one way at installation. The program is the same in both, so you can change the way later without a new build. In both ways the program is installed as `/usr/lib/scopewright/scopewright-capture`, and only root can write it.

| | Ask at each start (recommended) | A group |
|---|---|---|
| How it works | The system service polkit asks for an administrator's password | The file has capabilities, and members of a group can run it |
| Question at the start of a capture | Each time | Never |
| What another program of the same user can do | It can only make the question appear | It can record all traffic of the computer unnoticed |
| Suited to | A personal computer | A laboratory computer |

Scopewright shows on each source which way is set up.

### Ask at each start

1. Install the program with owner `root`, group `root`, and mode 0755.
2. Install [the polkit action](install/tech.vhrd.scopewright.capture.policy) in `/usr/share/polkit-1/actions/`.
3. For USB, install [the module list](install/scopewright-capture.modules.conf) as `/usr/lib/modules-load.d/scopewright-capture.conf`.

The action remembers no answer. With the value `auth_admin_keep` in place of `auth_admin`, every program of the user could capture for some minutes after one answer.

### A group

1. Install [the group](install/scopewright-capture.sysusers.conf) as `/usr/lib/sysusers.d/scopewright-capture.conf`, and create it with `systemd-sysusers`.
2. Install the program with owner `root`, group `scopewright-capture`, and mode 0750.
3. Give the file the capabilities `cap_net_raw,cap_net_admin=ep`. The second one allows a large buffer and promiscuous mode.
4. For USB, install [the device rule](install/60-scopewright-capture.rules) in `/usr/lib/udev/rules.d/`, and the module list as above.
5. Add each person who may capture to the group.

An update that replaces the file removes its capabilities, so repeat steps 2 and 3 after each one.

### Ways that were not chosen

- A device rule for `usbmon` alone covers USB but not network cards. It also lets every member of the group read all USB traffic, including what is typed on a keyboard, with any program. The group way includes it for USB.
- A socket of systemd would keep a privileged service reachable for every program that can open the socket. It would have to check by itself who asks, and polkit already does that.

## Limits

- **Speed.** The helper copies each packet with a system call. With packets of 64 bytes, it recorded 0.5 million packets per second without loss on a busy 24-core computer. At 1 million it lost 20 %, and at a full gigabit (1.49 million) it lost about half. It counts every lost packet. Larger packets are fewer: a full gigabit of 1,500-byte packets is 81,000 per second. The program [`gigabit`](examples/gigabit.rs) repeats the measurement.
- **Memory.** The helper itself used 19 MB. The kernel's buffer comes on top, with the size you ask for.
- **Times of the card.** The helper uses them only where the system has already turned them on.
- **Losses on USB.** The kernel's count for `usbmon` needs a call that no safe crate offers, so the capture says that losses are not counted.
- **Bluetooth.** The monitor of the Bluetooth stack needs a socket address that no safe crate offers.

## Tests

The tests run the helper in a network namespace of their own, with a virtual cable and packets they make. They never open a real card. Where a computer allows no such namespace, they say that they were skipped.
