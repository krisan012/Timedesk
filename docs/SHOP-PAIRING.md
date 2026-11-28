# Shop pairing (LAN auto-pin and passwordless connect)

For shops whose server and timer PCs share a LAN. The shop server finds its own
timer PCs ("stations"), pins them to Favorites, and connects without a password.
Customers at a station can't use this to reach any other machine, even with
local admin and even on a shared diskless image.

## How it works

- The shop server holds an Ed25519 **secret key**. Stations hold only the matching
  **public key**, which is not a secret and is the same on every station.
- Stations add a shop tag (a hash of the public key) to their LAN discovery answer.
  The shop server pins every station with its tag the first time it sees it, and
  scans again every 5 minutes. A station you unpin stays unpinned.
- To log in, the server signs the station's ID plus the fresh salt and challenge
  of that connection. The station verifies the signature. The signed login can't
  be replayed or reused on another station.
- The signed login is only sent and only accepted on an end-to-end encrypted
  connection, which the server opens only after verifying the station's identity
  key. Nobody in between (a customer on the LAN, a multi-ISP load balancer, a
  relay) can read or take over the session. It works the same direct or relayed,
  so shops whose MikroTik balancer spreads traffic across ISPs are covered.
- Normal passwords keep working. Nothing changes until a key is set.

## Working without the Timedesk server

- The first time the shop server reaches a station through the Timedesk server,
  it remembers that station's identity key (vouched for by the Timedesk server).
- From then on it connects to the station straight over the LAN on TCP port
  21120, encrypted to that remembered key, without the Timedesk server or the
  internet. This also avoids multi-ISP load balancers entirely.
- Stations only take these connections from LAN addresses, and only while a shop
  public key is set. If the key doesn't match (for example the station was
  reinstalled), the server falls back to the normal route and updates the key.
- The Windows Firewall rule the installer adds is per program, so the port needs
  no extra rule.

## Setup (run as admin on an installed Timedesk)

On the shop server:

    timedesk --shop server

It prints the shop public key. Keep a backup of the server's secret key
(`timedesk --option timedesk-shop-secret-key`); restore it on a replacement
server with `timedesk --shop server <secret-key>`.

On each timer PC, or once in the diskless image:

    timedesk --shop station <public-key>

Other commands: `--shop public-key` prints the key, `--shop off` turns pairing off.

## Notes

- The shop server must be kept out of customers' hands: whoever has its secret
  key can open every station.
- Unencrypted connections (direct IP access, or a deployment without a server
  key) fall back to the normal password prompt.
- A station must be reached once through the Timedesk server before the direct
  LAN route works for it.
- Each station needs its own Timedesk ID. Stations that boot from one diskless
  image with the same ID show up as one PC.
