import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/peer_card.dart';
import 'package:flutter_hbb/models/peer_model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:get/get.dart';
import 'package:provider/provider.dart';

// Option holding the IDs of this shop's PCs found on the LAN
// (`base::shop::OPTION_SHOP_PEERS`). Only a timer PC fills it.
const String _kOptionShopPeers = 'timedesk-shop-peers';

// TimeDesk home: the shop's own PCs found on the LAN, in a section of their
// own. They open without a password and are kept out of Favorites and the
// Recent history. Nothing shows on a PC that isn't a shop timer PC.
class ShopDevices extends StatefulWidget {
  const ShopDevices({Key? key}) : super(key: key);

  @override
  State<ShopDevices> createState() => _ShopDevicesState();
}

class _ShopDevicesState extends State<ShopDevices> {
  @override
  void initState() {
    super.initState();
    bind.mainLoadLanPeers();
  }

  Set<String> _shopIds() => bind
      .mainGetLocalOption(key: _kOptionShopPeers)
      .split(',')
      .map((e) => e.trim())
      .where((e) => e.isNotEmpty)
      .toSet();

  Widget _label(String text, Color color) => Text(translate(text).toUpperCase(),
          style: TextStyle(
              fontSize: 10.5,
              fontWeight: FontWeight.w600,
              letterSpacing: 0.9,
              color: color))
      .marginOnly(bottom: 10);

  // Sizes match the Recent devices grid.
  Widget _grid(List<Peer> peers) => Wrap(
        spacing: 12,
        runSpacing: 12,
        children: peers
            .map((p) => SizedBox(
                width: 220, height: 140, child: DiscoveredPeerCard(peer: p)))
            .toList(),
      );

  @override
  Widget build(BuildContext context) {
    final hint = Theme.of(context).hintColor;
    return ChangeNotifierProvider.value(
      value: gFFI.lanPeersModel,
      child: Consumer<Peers>(builder: (context, model, _) {
        final isTimer = bind.mainShopRole() == 'timer';
        final ids = _shopIds();
        final shop = model.peers.where((p) => ids.contains(p.id)).toList();
        // On the timer PC, other Timedesk PCs on the LAN can be added: open
        // one with its password and Timedesk offers to skip the password next time.
        final others = isTimer
            ? model.peers.where((p) => !ids.contains(p.id)).toList()
            : <Peer>[];
        if (shop.isEmpty && others.isEmpty) return const SizedBox.shrink();
        return ConstrainedBox(
          // A big shop scrolls here instead of pushing Recent devices away.
          constraints: const BoxConstraints(maxHeight: 320),
          child: SingleChildScrollView(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (shop.isNotEmpty) ...[
                  _label('LAN', hint),
                  _grid(shop).marginOnly(bottom: 16),
                ],
                if (others.isNotEmpty) ...[
                  _label('Other PCs on your LAN', hint),
                  Text(
                    translate(
                        'Connect once with its password to open it without one next time.'),
                    style: TextStyle(fontSize: 12, color: hint),
                  ).marginOnly(bottom: 10),
                  _grid(others).marginOnly(bottom: 16),
                ],
              ],
            ),
          ),
        );
      }),
    );
  }
}
