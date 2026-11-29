# Shop pairing (LAN auto-pin and passwordless connect)

For computer shops where the staff **timer PC** controls the **shop server**
(often headless) over the shop LAN. The timer PC finds the shop's managed PCs,
lists them in a "LAN" section on the home page, and opens them without a password. Nobody else on the
LAN, including customers with local admin on their own PCs, can use this to
reach anything.

Roles:

- **Timer PC** (staff only): holds the shop's secret key and opens the others.
  In code and options this is the "shop server" side (`timedesk-shop-secret-key`).
- **Managed PCs** (the shop server today; diskless customer PCs later): hold only
  the shop public key. In code these are "stations" (`timedesk-shop-public-key`).

## How it works

- Managed PCs add a shop tag (a hash of the public key) to their LAN discovery
  answer. The timer PC lists every PC with its tag in "LAN" (kept out of
  Favorites and the Recent history) and scans again every 5 minutes.
- To log in, the timer PC signs the managed PC's ID plus the fresh salt and
  challenge of that connection. The managed PC verifies the signature. A signed
  login can't be replayed or reused on another PC.
- The signed login is only sent and only accepted on an end-to-end encrypted
  connection, opened only after the managed PC's identity key was verified.
  Nobody in between (a customer on the LAN, a multi-ISP load balancer, a relay)
  can read or take over the session. Direct or relayed, it works the same.
- A signed login also skips "accept by click", so nobody needs to be at the
  managed PC (or its monitor).
- Normal passwords keep working. Nothing changes until a key is set.

## Working without the Timedesk server

- The first time the timer PC reaches a managed PC through the Timedesk server,
  it remembers that PC's identity key (vouched for by the Timedesk server).
- From then on it connects straight over the LAN on TCP port 21120, encrypted to
  that remembered key, without the Timedesk server or the internet. This also
  avoids multi-ISP load balancers entirely.
- Managed PCs only take these connections from LAN addresses, and only while a
  shop public key is set. If the key doesn't match (for example after a
  reinstall), the timer PC falls back to the normal route and updates the key.
- The Windows Firewall rule the installer adds is per program, so the port needs
  no extra rule.

## Setup in the app (no commands)

One installer for every PC. LAN access is **off by default**.

1. Install Timedesk on the shop server normally. Nothing to tick.
2. On the staff PC, tick **"LAN discovery: find your shop server on this LAN
   and open it without a password"** in the installer. Settings > Security >
   LAN access only shows on a PC set up this way (and on a paired server).
3. On the staff PC, the home page lists the server under "Other PCs on your
   LAN". Connect to it once with its **server password** (see below; "1"
   until the shop sets one). The first time, Timedesk asks the staff to set
   their own server password, then goes on to step 4.
4. Timedesk asks **"Open this PC without a password?"**. Choose **Yes**. The staff
   PC hands the server its public key over that encrypted, password-checked
   session.
5. The server moves to the "LAN" section and opens without a password from then on.

The question only appears for PCs found on the same LAN. A server accepts up
to 8 PCs this way (for example a second staff PC), each with its own key.

The server only accepts this from a session that logged in with its permanent
password, or its server password once that is no longer the default "1", over
an encrypted connection, so being let in once by a click or a
one-time password can't be turned into lasting passwordless access. Choosing
"No" stops the question for that PC on this staff PC; Settings > Security >
LAN access > **Ask again about PCs I said No to** brings it back.

Settings > Security > LAN access > **Turn off** undoes it on either side. On the
server that removes every PC allowed in.

## Server password (TimeDesk Host)

A TimeDesk Host (the shop server) takes three passwords:

| Password | Who uses it | Where it works |
| --- | --- | --- |
| One-time code | anyone it is read out to | anywhere, changes after each use |
| Permanent password | Timelapse HQ / support only | anywhere |
| **Server password** | the shop's staff | **same LAN only** |

- No rules: any text of one character or more. The Host installer has a
  **Server password** field; left empty, it stays **"1"**.
- Same LAN only: the server checks the address the connection comes from
  (private IPv4, IPv6 unique/link local). A relayed connection comes from the
  relay's public address, so the server password never works through the relay
  or from the internet. If the staff PC ends up relayed (for example two ISPs
  behind a load balancer), it needs LAN access (above) or the direct LAN route.
- First time: whoever opens the server with "1" is asked to **"Set a server
  password"** ("easy to remember; you can change it anytime in the TimeDesk
  window on this PC"). "Later" asks again on the next connection while it is
  still "1".
- Change it anytime on the server: the **Server password** card in the TimeDesk
  Host window (pencil button), also from a remote session to the server.
- While it is still "1" it can't be used to turn on LAN access, because every
  PC on the LAN knows "1".
- Wrong guesses count toward the normal per-address login limits.
- Stored encrypted with the machine key in the option
  `timedesk-server-password` (empty = still "1"). Code: `libs/base/src/server_password.rs`,
  `validate_server_password` in `src/server/connection.rs`.

## Setup with commands (mass installs; run as admin on an installed Timedesk)

On the staff timer PC:

    timedesk --shop timer

It prints the shop public key. Keep a backup of the secret key
(`timedesk --option timedesk-shop-secret-key`); restore it on a replacement
timer PC with `timedesk --shop timer <secret-key>`.

On the shop server, in the same script that installs Timedesk (so a headless
server needs no screen):

    timedesk --shop managed <public-key>

(This replaces any PCs the server already allowed in.)

Then on the timer PC, open Timedesk: the server shows up under "LAN".
The first connection needs the Timedesk server online; after that the LAN route
works even when it isn't.

Other commands: `--shop public-key` prints the key, `--shop off` turns pairing
off. For MSI or scripted installs of the staff PC, `--shop timer` does the same
as the installer checkbox.

## Notes

- The timer PC must stay staff-only: whoever has its secret key can open every
  managed PC.
- Unencrypted connections (direct IP access, or a deployment without a server
  key) fall back to the normal password prompt.
- A managed PC must be reached once through the Timedesk server before the
  direct LAN route works for it.
- Each managed PC needs its own Timedesk ID. PCs that boot one diskless image
  with the same ID show up as one PC.
