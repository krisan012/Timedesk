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
          color: color));

  // One group: a label over a row of cards the size of the Recent devices grid.
  Widget _group(String label, List<Peer> peers, Color hint, {String? tip}) =>
      Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(mainAxisSize: MainAxisSize.min, children: [
            _label(label, hint),
            if (tip != null)
              Tooltip(
                message: translate(tip),
                child: Icon(Icons.info_outline, size: 13, color: hint)
                    .marginOnly(left: 5),
              ),
          ]).marginOnly(bottom: 10),
          Row(
            mainAxisSize: MainAxisSize.min,
            children: peers
                .map((p) => SizedBox(
                        width: 220,
                        height: 140,
                        child: DiscoveredPeerCard(peer: p))
                    .marginOnly(right: 12))
                .toList(),
          ),
        ],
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
        // One row of cards that scrolls sideways, so the home page keeps room
        // for Recent devices even at the smallest window size.
        return SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          // Room for the card shadows.
          padding: const EdgeInsets.only(bottom: 16, right: 12),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (shop.isNotEmpty) _group('LAN', shop, hint).marginOnly(right: 12),
              if (others.isNotEmpty)
                _group('Other PCs on your LAN', others, hint,
                    tip:
                        'Connect once with its password to open it without one next time.'),
            ],
          ),
        );
      }),
    );
  }
}
