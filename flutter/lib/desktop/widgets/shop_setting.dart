import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:get/get.dart';

// Settings > Security > Shop: one button to make this the shop's timer PC.
// Managed PCs (the shop server) join from the timer PC: open them once with
// their password and answer "Add to shop".
class ShopSetting extends StatefulWidget {
  final bool enabled;
  const ShopSetting({Key? key, required this.enabled}) : super(key: key);

  @override
  State<ShopSetting> createState() => _ShopSettingState();
}

class _ShopSettingState extends State<ShopSetting> {
  late String _role = bind.mainShopRole();

  Future<void> _makeTimer() async {
    final ok = await _confirm(
        'Make this the shop\'s timer PC?',
        'This PC will open the shop\'s PCs without a password. Only do this '
            'on a staff PC that customers never use.');
    if (!ok) return;
    final err = await bind.mainShopMakeTimer();
    if (err.isNotEmpty) {
      showToast(translate(err));
    }
    setState(() => _role = bind.mainShopRole());
  }

  Future<void> _leave() async {
    final ok = await _confirm(
        _role == 'timer'
            ? 'Stop being the timer PC?'
            : 'Remove this PC from the shop?',
        _role == 'timer'
            ? 'The shop\'s PCs will ask for their password again. To make a '
                'new timer PC later, each PC has to be added again.'
            : 'The timer PC will need this PC\'s password again.');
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
        status = 'This is the shop\'s timer PC. Shop PCs on the LAN are listed '
            'on the home page and open without a password. To add a PC, open '
            'it once with its password and choose "Add to shop".';
        buttons = [
          dialogButton('Stop being the timer PC',
              onPressed: widget.enabled ? _leave : null, isOutline: true),
        ];
        break;
      case 'managed':
        status = 'This PC is in a shop. The shop\'s timer PC opens it without a '
            'password.';
        buttons = [
          dialogButton('Remove from shop',
              onPressed: widget.enabled ? _leave : null, isOutline: true),
        ];
        break;
      default:
        status = 'Use this on the staff timer PC so it can open the shop\'s PCs '
            'on the LAN without a password.';
        buttons = [
          dialogButton('Make this the timer PC',
              onPressed: widget.enabled ? _makeTimer : null),
        ];
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(translate(status), style: TextStyle(color: hint)),
        const SizedBox(height: 10),
        Wrap(spacing: 8, runSpacing: 8, children: buttons),
      ],
    ).paddingSymmetric(horizontal: 16, vertical: 8);
  }
}
