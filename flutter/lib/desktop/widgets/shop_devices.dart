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

  @override
  Widget build(BuildContext context) {
    final hint = Theme.of(context).hintColor;
    return ChangeNotifierProvider.value(
      value: gFFI.lanPeersModel,
      child: Consumer<Peers>(builder: (context, model, _) {
        final ids = _shopIds();
        final peers = model.peers.where((p) => ids.contains(p.id)).toList();
        if (peers.isEmpty) return const SizedBox.shrink();
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(translate('Shop PCs').toUpperCase(),
                    style: TextStyle(
                        fontSize: 10.5,
                        fontWeight: FontWeight.w600,
                        letterSpacing: 0.9,
                        color: hint))
                .marginOnly(bottom: 10),
            // Sizes match the Recent devices grid; a big shop scrolls here
            // instead of pushing Recent devices off the page.
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 292),
              child: SingleChildScrollView(
                child: Wrap(
                  spacing: 12,
                  runSpacing: 12,
                  children: peers
                      .map((p) => SizedBox(
                          width: 220,
                          height: 140,
                          child: DiscoveredPeerCard(peer: p)))
                      .toList(),
                ),
              ),
            ),
          ],
        ).marginOnly(bottom: 16);
      }),
    );
  }
}
