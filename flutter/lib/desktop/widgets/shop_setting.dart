import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:get/get.dart';

// Settings > Security > LAN access: one button on the staff PC (the "timer
// PC" in `base::shop`). The server joins from there: connect to it once with
// its password and answer "Yes" to "Open this PC without a password?".
class ShopSetting extends StatefulWidget {
  final bool enabled;
  const ShopSetting({Key? key, required this.enabled}) : super(key: key);

  @override
  State<ShopSetting> createState() => _ShopSettingState();
}

class _ShopSettingState extends State<ShopSetting> {
  late String _role = bind.mainShopRole();

  Future<void> _makeTimer() async {
    final ok = await _confirm('Turn on LAN access?',
        'This PC will open your server without a password. Only turn this on for a staff PC.');
    if (!ok) return;
    final err = await bind.mainShopMakeTimer();
    if (err.isNotEmpty) {
      showToast(translate(err));
    }
    setState(() => _role = bind.mainShopRole());
  }

  Future<void> _leave() async {
    final ok = await _confirm(
        'Turn off LAN access?',
        _role == 'timer'
            ? 'Your PCs will ask for their password again.'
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
        status = 'Turn on to open your server from this PC without a password.';
        buttons = [
          dialogButton('Turn on',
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
