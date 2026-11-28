import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:get/get.dart';

// Settings > Security > LAN access. Shown only on a PC set up with the
// installer's "LAN discovery" checkbox (the "timer PC" in `base::shop`) and on
// a server that PC was paired with. LAN discovery is turned on at install.
class ShopSetting extends StatefulWidget {
  final bool enabled;
  const ShopSetting({Key? key, required this.enabled}) : super(key: key);

  @override
  State<ShopSetting> createState() => _ShopSettingState();
}

class _ShopSettingState extends State<ShopSetting> {
  late String _role = bind.mainShopRole();

  // Local option holding the PCs this PC was told not to ask about again
  // (`OPTION_SHOP_DECLINED` in src/lan.rs).
  static const _kDeclined = 'timedesk-shop-declined';

  bool get _hasDeclined =>
      bind.mainGetLocalOption(key: _kDeclined).trim().isNotEmpty;

  Future<void> _askAgain() async {
    await bind.mainSetLocalOption(key: _kDeclined, value: '');
    setState(() {});
    showToast(translate('Done'));
  }

  Future<void> _leave() async {
    final ok = await _confirm(
        'Turn off LAN access?',
        _role == 'timer'
            ? 'Your PCs will ask for their password again. To turn it back on, reinstall Timedesk with "LAN discovery" ticked.'
            : 'Your staff PC will need this PC\'s password again.');
    if (!ok) return;
    await bind.mainShopLeave();
    setState(() => _role = '');
  }

  Future<bool> _confirm(String title, String text) async {
    final res = await gFFI.dialogManager.show<bool>(
      (setState, close, context) => CustomAlertDialog(
        title: Text(translate(title)),
        content: Text(translate(text)),
        actions: [
          dialogButton('Cancel', onPressed: () => close(false), isOutline: true),
          dialogButton('OK', onPressed: () => close(true)),
        ],
        onCancel: () => close(false),
        onSubmit: () => close(true),
      ),
    );
    return res == true;
  }

  @override
  Widget build(BuildContext context) {
    final hint = Theme.of(context).hintColor;
    final String status;
    final List<Widget> buttons;
    switch (_role) {
      case 'timer':
        status = 'On. This PC opens your server without a password. To add a '
            'PC, connect to it once with its password and choose "Yes".';
        buttons = [
          dialogButton('Turn off',
              onPressed: widget.enabled ? _leave : null, isOutline: true),
        ];
        break;
      case 'managed':
        status = 'Your staff PC can open this PC without a password.';
        buttons = [
          dialogButton('Turn off',
              onPressed: widget.enabled ? _leave : null, isOutline: true),
        ];
        break;
      default:
        status = 'Off.';
        buttons = [];
    }
    if (_role == 'timer' && _hasDeclined) {
      buttons.add(dialogButton('Ask again about PCs I said No to',
          onPressed: widget.enabled ? _askAgain : null, isOutline: true));
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(translate(status), style: TextStyle(color: hint)),
        const SizedBox(height: 10),
        if (buttons.isNotEmpty)
          Wrap(spacing: 8, runSpacing: 8, children: buttons),
      ],
    ).paddingSymmetric(horizontal: 16, vertical: 8);
  }
}
