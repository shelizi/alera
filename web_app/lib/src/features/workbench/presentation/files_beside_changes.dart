import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/material.dart';

/// A list of files beside the changes of one, or above them without much room.
class const FilesBesideChanges({
  super.key,
  required final Widget files,
  required final Widget changes,
}) extends StatelessWidget {
  static const _besideFrom = 620.0;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => box.maxWidth < _besideFrom
        ? Column(
            children: [
              SizedBox(
                height: math.min(220, box.maxHeight * .45),
                child: files,
              ),
              const Divider(height: 1, color: AleraTokens.borderSubtle),
              Expanded(child: changes),
            ],
          )
        : Row(
            crossAxisAlignment: .stretch,
            children: [
              SizedBox(width: math.min(310, box.maxWidth * .36), child: files),
              const VerticalDivider(width: 1, color: AleraTokens.borderSubtle),
              Expanded(child: changes),
            ],
          ),
  );
}
