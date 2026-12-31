part of 'alera_localizations.dart';

/// Pairing and the mobile gateway. Placeholders in {braces} are filled after
/// lookup.
const Map<String, String> _traditionalChineseDeviceAccess = <String, String>{
  'Generates a one-time QR offer for the Alera mobile app. The QR is only shown at creation time.':
      '為 Alera 手機 App 產生一次性的 QR Code 邀請。QR Code 只在建立時顯示。',
  'Optional wss://host:port the phone connects to. Leave empty to use the bind host.':
      '選填，手機要連線的 wss://host:port。留空則使用綁定 Host。',
  'Pending offers waiting to be claimed. The QR for an existing offer cannot be shown again - cancel it and generate a new one.':
      '等待使用的配對邀請。既有邀請的 QR Code 無法再次顯示，請取消後重新產生。',
  'Wildcard bind hosts require an explicit wss:// endpoint to create an offer':
      '綁定所有介面時，必須指定 wss:// 端點才能建立邀請',
  'WebSocket listener the mobile companion app connects to. Applying changes restarts the gateway and disconnects connected devices.':
      '手機 App 連線用的 WebSocket 監聽服務。套用變更會重新啟動 Gateway，並中斷已連線的裝置。',
  'Only this machine can reach the gateway.': '只有這台電腦可以連到 Gateway。',
  'Devices on your Tailnet reach the gateway over Tailscale.':
      '你 Tailnet 上的裝置透過 Tailscale 連到 Gateway。',
  'Devices on your NetBird network reach the gateway over NetBird.':
      '你 NetBird 網路上的裝置透過 NetBird 連到 Gateway。',
  'Direct encrypted connection over your local Wi-Fi, Ethernet or private VPN.':
      '透過本機 Wi-Fi、乙太網路或私人 VPN 直接加密連線。',
  'Configure the bind host and endpoint yourself.': '自行設定綁定 Host 和端點。',
  'If the phone cannot connect, allow Alera through Windows Firewall for incoming connections on the gateway port.':
      '如果手機無法連線，請在 Windows 防火牆允許 Alera 在 Gateway 連接埠接受連入連線。',
  'The runtime does not report Tailscale - update the Alera CLI.':
      'Runtime 沒有回報 Tailscale，請更新 Alera CLI。',
  'Install Tailscale on this machine to use this mode.':
      '請在這台電腦安裝 Tailscale 才能使用這個模式。',
  'Run "tailscale up" and sign in to your Tailnet.':
      '請執行「tailscale up」並登入你的 Tailnet。',
  'Devices signed in to the same Tailnet can pair and connect.':
      '登入同一個 Tailnet 的裝置可以配對並連線。',
  'Tailscale is running but reported no Tailnet IPv4 address.':
      'Tailscale 正在執行，但沒有回報 Tailnet IPv4 位址。',
  'The runtime does not report NetBird - update the Alera CLI.':
      'Runtime 沒有回報 NetBird，請更新 Alera CLI。',
  'Install NetBird on this machine to use this mode.':
      '請在這台電腦安裝 NetBird 才能使用這個模式。',
  'Run "netbird up" and sign in to your network.': '請執行「netbird up」並登入你的網路。',
  'NetBird is connected but reported no NetBird IPv4 address.':
      'NetBird 已連線，但沒有回報 NetBird IPv4 位址。',
  'Endpoint must be a ws:// or wss:// URL with an explicit port':
      '端點必須是有指定連接埠的 ws:// 或 wss:// 網址',
  'Endpoint port must be between 1 and 65535': '端點的連接埠必須介於 1 到 65535',
  'Endpoints outside loopback or a private overlay must use wss://':
      '本機迴路或私人覆疊網路以外的端點必須使用 wss://',
  'ws:// endpoint port must match the enabled gateway port {port}':
      'ws:// 端點的連接埠必須和已啟用的 Gateway 連接埠 {port} 相同',
  'Wildcard bind hosts require an explicit wss:// endpoint when linking (for example wss://<host-or-vpn-name>:{port})':
      '綁定所有介面時，連結裝置必須指定 wss:// 端點（例如 wss://<host-or-vpn-name>:{port}）',
  'Devices connect over a private overlay network - both devices must be connected to the same overlay':
      '裝置透過私人覆疊網路連線，兩台裝置必須連到同一個網路',
  'Devices outside this machine must connect through wss:// - use a TLS proxy or a VPN address and provide a custom endpoint':
      '這台電腦以外的裝置必須透過 wss:// 連線，請使用 TLS 代理或 VPN 位址，並填寫自訂端點',
  'Running · {address}': '執行中 · {address}',
  'Connected - {address}': '已連線 - {address}',
  'Devices connected to the same NetBird network can pair and connect. DNS: {dns}; interface: {interface}.':
      '連線到相同 NetBird 網路的裝置可以配對並連線。DNS：{dns}；介面：{interface}。',
  'unavailable': '無法取得',
  'Revoke {name}': '撤銷 {name}',
  'Delete {name}': '刪除 {name}',
};

const Map<String, String> _simplifiedChineseDeviceAccess = <String, String>{
  'Generates a one-time QR offer for the Alera mobile app. The QR is only shown at creation time.':
      '为 Alera 手机 App 生成一次性的 QR Code 邀请。QR Code 只在创建时显示。',
  'Optional wss://host:port the phone connects to. Leave empty to use the bind host.':
      '选填，手机要连接的 wss://host:port。留空则使用绑定 Host。',
  'Pending offers waiting to be claimed. The QR for an existing offer cannot be shown again - cancel it and generate a new one.':
      '等待使用的配对邀请。已有邀请的 QR Code 无法再次显示，请取消后重新生成。',
  'Wildcard bind hosts require an explicit wss:// endpoint to create an offer':
      '绑定所有接口时，必须指定 wss:// 端点才能创建邀请',
  'WebSocket listener the mobile companion app connects to. Applying changes restarts the gateway and disconnects connected devices.':
      '手机 App 连接用的 WebSocket 监听服务。应用变更会重新启动 Gateway，并断开已连接的设备。',
  'Only this machine can reach the gateway.': '只有这台电脑可以连接到 Gateway。',
  'Devices on your Tailnet reach the gateway over Tailscale.':
      '你 Tailnet 上的设备通过 Tailscale 连接到 Gateway。',
  'Devices on your NetBird network reach the gateway over NetBird.':
      '你 NetBird 网络上的设备通过 NetBird 连接到 Gateway。',
  'Direct encrypted connection over your local Wi-Fi, Ethernet or private VPN.':
      '通过本地 Wi-Fi、以太网或私有 VPN 直接加密连接。',
  'Configure the bind host and endpoint yourself.': '自行设置绑定 Host 和端点。',
  'If the phone cannot connect, allow Alera through Windows Firewall for incoming connections on the gateway port.':
      '如果手机无法连接，请在 Windows 防火墙允许 Alera 在 Gateway 端口接受传入连接。',
  'The runtime does not report Tailscale - update the Alera CLI.':
      'Runtime 没有提供 Tailscale 的信息，请更新 Alera CLI。',
  'Install Tailscale on this machine to use this mode.':
      '请在这台电脑安装 Tailscale 才能使用此模式。',
  'Run "tailscale up" and sign in to your Tailnet.':
      '请运行“tailscale up”并登录你的 Tailnet。',
  'Devices signed in to the same Tailnet can pair and connect.':
      '登录同一个 Tailnet 的设备可以配对并连接。',
  'Tailscale is running but reported no Tailnet IPv4 address.':
      'Tailscale 正在运行，但没有提供 Tailnet IPv4 地址。',
  'The runtime does not report NetBird - update the Alera CLI.':
      'Runtime 没有提供 NetBird 的信息，请更新 Alera CLI。',
  'Install NetBird on this machine to use this mode.':
      '请在这台电脑安装 NetBird 才能使用此模式。',
  'Run "netbird up" and sign in to your network.': '请运行“netbird up”并登录你的网络。',
  'NetBird is connected but reported no NetBird IPv4 address.':
      'NetBird 已连接，但没有提供 NetBird IPv4 地址。',
  'Endpoint must be a ws:// or wss:// URL with an explicit port':
      '端点必须是指定了端口的 ws:// 或 wss:// 网址',
  'Endpoint port must be between 1 and 65535': '端点的端口必须介于 1 到 65535',
  'Endpoints outside loopback or a private overlay must use wss://':
      '本机回环或私有覆盖网络以外的端点必须使用 wss://',
  'ws:// endpoint port must match the enabled gateway port {port}':
      'ws:// 端点的端口必须与已启用的 Gateway 端口 {port} 相同',
  'Wildcard bind hosts require an explicit wss:// endpoint when linking (for example wss://<host-or-vpn-name>:{port})':
      '绑定所有接口时，关联设备必须指定 wss:// 端点（例如 wss://<host-or-vpn-name>:{port}）',
  'Devices connect over a private overlay network - both devices must be connected to the same overlay':
      '设备通过私有覆盖网络连接，两台设备必须连接到同一个网络',
  'Devices outside this machine must connect through wss:// - use a TLS proxy or a VPN address and provide a custom endpoint':
      '这台电脑以外的设备必须通过 wss:// 连接，请使用 TLS 代理或 VPN 地址，并填写自定义端点',
  'Running · {address}': '运行中 · {address}',
  'Connected - {address}': '已连接 - {address}',
  'Devices connected to the same NetBird network can pair and connect. DNS: {dns}; interface: {interface}.':
      '连接到相同 NetBird 网络的设备可以配对并连接。DNS：{dns}；接口：{interface}。',
  'unavailable': '无法获取',
  'Revoke {name}': '撤销 {name}',
  'Delete {name}': '删除 {name}',
};

const Map<String, String> _japaneseDeviceAccess = <String, String>{
  'Generates a one-time QR offer for the Alera mobile app. The QR is only shown at creation time.':
      'Alera モバイルアプリ用の 1 回限りの QR コード招待を生成します。QR コードは作成時にのみ表示されます。',
  'Optional wss://host:port the phone connects to. Leave empty to use the bind host.':
      '任意。スマートフォンが接続する wss://host:port です。空欄の場合はバインドホストを使います。',
  'Pending offers waiting to be claimed. The QR for an existing offer cannot be shown again - cancel it and generate a new one.':
      '使用待ちのペアリング招待です。既存の招待の QR コードは再表示できません。取り消して新しく生成してください。',
  'Wildcard bind hosts require an explicit wss:// endpoint to create an offer':
      'すべてのインターフェイスにバインドする場合、招待の作成には wss:// エンドポイントの指定が必要です',
  'WebSocket listener the mobile companion app connects to. Applying changes restarts the gateway and disconnects connected devices.':
      'モバイルアプリが接続する WebSocket リスナーです。変更を適用するとゲートウェイが再起動し、接続中のデバイスは切断されます。',
  'Only this machine can reach the gateway.': 'このコンピューターだけがゲートウェイに接続できます。',
  'Devices on your Tailnet reach the gateway over Tailscale.':
      'Tailnet 上のデバイスは Tailscale 経由でゲートウェイに接続します。',
  'Devices on your NetBird network reach the gateway over NetBird.':
      'NetBird ネットワーク上のデバイスは NetBird 経由でゲートウェイに接続します。',
  'Direct encrypted connection over your local Wi-Fi, Ethernet or private VPN.':
      'ローカルの Wi-Fi、イーサネット、またはプライベート VPN による直接の暗号化接続です。',
  'Configure the bind host and endpoint yourself.': 'バインドホストとエンドポイントを自分で設定します。',
  'If the phone cannot connect, allow Alera through Windows Firewall for incoming connections on the gateway port.':
      'スマートフォンから接続できない場合は、Windows ファイアウォールでゲートウェイのポートへの受信接続を Alera に許可してください。',
  'The runtime does not report Tailscale - update the Alera CLI.':
      'ランタイムから Tailscale の情報を取得できません。Alera CLI を更新してください。',
  'Install Tailscale on this machine to use this mode.':
      'このモードを使うには、このコンピューターに Tailscale をインストールしてください。',
  'Run "tailscale up" and sign in to your Tailnet.':
      '「tailscale up」を実行し、Tailnet にサインインしてください。',
  'Devices signed in to the same Tailnet can pair and connect.':
      '同じ Tailnet にサインインしているデバイスをペアリングして接続できます。',
  'Tailscale is running but reported no Tailnet IPv4 address.':
      'Tailscale は実行中ですが、Tailnet の IPv4 アドレスを取得できません。',
  'The runtime does not report NetBird - update the Alera CLI.':
      'ランタイムから NetBird の情報を取得できません。Alera CLI を更新してください。',
  'Install NetBird on this machine to use this mode.':
      'このモードを使うには、このコンピューターに NetBird をインストールしてください。',
  'Run "netbird up" and sign in to your network.':
      '「netbird up」を実行し、ネットワークにサインインしてください。',
  'NetBird is connected but reported no NetBird IPv4 address.':
      'NetBird は接続中ですが、NetBird の IPv4 アドレスを取得できません。',
  'Endpoint must be a ws:// or wss:// URL with an explicit port':
      'エンドポイントは、ポートを指定した ws:// または wss:// の URL にしてください',
  'Endpoint port must be between 1 and 65535':
      'エンドポイントのポートは 1 から 65535 の範囲で指定してください',
  'Endpoints outside loopback or a private overlay must use wss://':
      'ループバックまたはプライベートオーバーレイ以外のエンドポイントは wss:// を使う必要があります',
  'ws:// endpoint port must match the enabled gateway port {port}':
      'ws:// エンドポイントのポートは、有効なゲートウェイのポート {port} と一致させてください',
  'Wildcard bind hosts require an explicit wss:// endpoint when linking (for example wss://<host-or-vpn-name>:{port})': 'すべてのインターフェイスにバインドする場合、デバイスのリンク時に wss:// エンドポイントの指定が必要です（例：wss://<host-or-vpn-name>:{port}）',
  'Devices connect over a private overlay network - both devices must be connected to the same overlay':
      'デバイスはプライベートオーバーレイネットワーク経由で接続します。両方のデバイスを同じネットワークに接続してください',
  'Devices outside this machine must connect through wss:// - use a TLS proxy or a VPN address and provide a custom endpoint': 'このコンピューター以外のデバイスは wss:// で接続する必要があります。TLS プロキシまたは VPN アドレスを使い、カスタムエンドポイントを指定してください',
  'Running · {address}': '実行中 · {address}',
  'Connected - {address}': '接続済み - {address}',
  'Devices connected to the same NetBird network can pair and connect. DNS: {dns}; interface: {interface}.': '同じ NetBird ネットワークに接続しているデバイスをペアリングして接続できます。DNS：{dns}、インターフェイス：{interface}。',
  'unavailable': '取得できません',
  'Revoke {name}': '{name} を無効化',
  'Delete {name}': '{name} を削除',
};

/// Texts that arrive with their values already in them.
final _deviceAccessPatterns = <String, RegExp>{
  'ws:// endpoint port must match the enabled gateway port {port}': RegExp(
    r'^ws:// endpoint port must match the enabled gateway port (?<port>\d+)$',
  ),
  'Wildcard bind hosts require an explicit wss:// endpoint when linking (for example wss://<host-or-vpn-name>:{port})':
      RegExp(
        r'^Wildcard bind hosts require an explicit wss:// endpoint when linking '
        r'\(for example wss://<host-or-vpn-name>:(?<port>\d+)\)$',
      ),
  'Running · {address}': RegExp(r'^Running · (?<address>.+)$'),
  'Connected - {address}': RegExp(r'^Connected - (?<address>.+)$'),
  'Devices connected to the same NetBird network can pair and connect. DNS: {dns}; interface: {interface}.':
      RegExp(
        r'^Devices connected to the same NetBird network can pair and connect\. '
        r'DNS: (?<dns>.+); interface: (?<interface>.+)\.$',
      ),
};

String? _translateDeviceAccess(String source, Map<String, String> table) {
  if (table[source] case final known?) return known;
  for (final MapEntry(:key, value: pattern) in _deviceAccessPatterns.entries) {
    final match = pattern.firstMatch(source);
    if (match == null) continue;
    return table[key]!.replaceAllMapped(RegExp(r'\{(\w+)\}'), (placeholder) {
      final value = match.namedGroup(placeholder[1]!)!;
      return value == 'unavailable' ? table[value]! : value;
    });
  }
  return null;
}
