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
  of that connection. The station verifies the signature and accepts it only
  from a LAN address (private IPv4, link-local, IPv6 ULA). The signed login can't
  be replayed or reused on another station.
- Normal passwords keep working. Nothing changes until a key is set.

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
- Connections that arrive through a public relay aren't on the LAN and fall back
  to the normal password prompt.
- Each station needs its own Timedesk ID. Stations that boot from one diskless
  image with the same ID show up as one PC.
