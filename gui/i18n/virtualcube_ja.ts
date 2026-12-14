<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE TS>
<TS version="2.1" language="ja_JP">
<context>
    <name>DisplayItem</name>
    <message>
        <location filename="../src/displayitem.cpp" line="308"/>
        <source>Cannot open the screen: %1</source>
        <translation>画面を開けません: %1</translation>
    </message>
</context>
<context>
    <name>Engine</name>
    <message>
        <location filename="../qml/EngineStrings.js" line="7"/>
        <source>KVM cannot be used (/dev/kvm is not open to this user): the machine runs in software emulation, which is much slower. Join the kvm group to fix this.</source>
        <translation>KVM を使えません (/dev/kvm がこのユーザーに開かれていません)。マシンはソフトウェアエミュレーションで動くため、大幅に遅くなります。kvm グループに参加すると解決します。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="8"/>
        <source>This host has no KVM (is virtualization turned on in the firmware?): the machine runs in software emulation, which is much slower.</source>
        <translation>このホストには KVM がありません (ファームウェアで仮想化が有効になっていますか?)。マシンはソフトウェアエミュレーションで動くため、大幅に遅くなります。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="9"/>
        <source>The CUBE device is off: this QEMU has no vfio-user client (QEMU 10.1 or later). The guest agent, clipboard and display resizing will not work.</source>
        <translation>CUBE デバイスはオフです: この QEMU には vfio-user クライアントがありません (QEMU 10.1 以降が必要)。ゲストエージェント、クリップボード共有、画面サイズの追従は使えません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="10"/>
        <source>The screen is shown in VirtualCUBE&apos;s window: this QEMU has no GTK display.</source>
        <translation>画面は VirtualCUBE のウィンドウに表示します: この QEMU には GTK ディスプレイがありません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="11"/>
        <source>3D graphics are off for this start: no QEMU on this host has virglrenderer. The guest gets the Basic GPU. Install 3D graphics from Host setup.</source>
        <translation>今回の起動では 3D グラフィックスがオフです: このホストの QEMU はどれも virglrenderer を持っていません。ゲストにはベーシック GPU が渡されます。「ホストの設定」から 3D グラフィックスをインストールしてください。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="12"/>
        <source>3D graphics are off for this start: the host has no GPU render node this user can open (/dev/dri/renderD*). The guest gets the Basic GPU.</source>
        <translation>今回の起動では 3D グラフィックスがオフです: このユーザーが開ける GPU レンダーノード (/dev/dri/renderD*) がありません。ゲストにはベーシック GPU が渡されます。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="13"/>
        <source>3D graphics are off for this start: this QEMU has no egl-headless display. The guest gets the Basic GPU. Install 3D graphics from Host setup.</source>
        <translation>今回の起動では 3D グラフィックスがオフです: この QEMU には egl-headless ディスプレイがありません。ゲストにはベーシック GPU が渡されます。「ホストの設定」から 3D グラフィックスをインストールしてください。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="14"/>
        <source>Vulkan (Venus) is off: it needs QEMU 9.2 or later.</source>
        <translation>Vulkan (Venus) はオフです: QEMU 9.2 以降が必要です。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="15"/>
        <source>Vulkan (Venus) is off: this QEMU&apos;s virtio-gpu has no Venus (it needs virglrenderer 1.0 or later).</source>
        <translation>Vulkan (Venus) はオフです: この QEMU の virtio-gpu は Venus に対応していません (virglrenderer 1.0 以降が必要)。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="16"/>
        <source>Vulkan (Venus) is off: it needs host memory for the GPU (gpu.hostmem_mib).</source>
        <translation>Vulkan (Venus) はオフです: GPU 用のホストメモリ (gpu.hostmem_mib) が必要です。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="17"/>
        <source>Secure Boot is off: no UEFI firmware with Secure Boot is installed.</source>
        <translation>セキュアブートはオフです: セキュアブート対応の UEFI ファームウェアがインストールされていません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="18"/>
        <source>The machine boots with BIOS: no UEFI firmware is installed. Windows 11 needs UEFI.</source>
        <translation>マシンは BIOS で起動します: UEFI ファームウェアがインストールされていません。Windows 11 には UEFI が必要です。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="19"/>
        <source>The TPM is off: swtpm is not installed. Windows 11&apos;s installer needs it.</source>
        <translation>TPM はオフです: swtpm がインストールされていません。Windows 11 のインストーラーには TPM が必要です。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="20"/>
        <source>User networking is off: passt is not installed and this QEMU has no slirp. The machine has no network.</source>
        <translation>ユーザーネットワークはオフです: passt がインストールされておらず、この QEMU には slirp もありません。マシンはネットワークに接続できません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="21"/>
        <source>Sound is muted: this QEMU has none of the PipeWire, PulseAudio or ALSA audio drivers.</source>
        <translation>サウンドはミュートです: この QEMU には PipeWire、PulseAudio、ALSA のどのオーディオドライバーもありません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="22"/>
        <source>No VR headset is plugged in: none was passed through.</source>
        <translation>VR ヘッドセットが接続されていないため、パススルーしていません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="23"/>
        <source>The Guest Tools CD is not attached: every SATA port has a disk or CD-ROM.</source>
        <translation>ゲストツール CD は接続していません: SATA ポートがすべてディスクか CD-ROM で使われています。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="24"/>
        <source>QEMU is not installed.</source>
        <translation>QEMU がインストールされていません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="25"/>
        <source>Machines run at the host CPU&apos;s speed.</source>
        <translation>マシンはホストの CPU と同じ速さで動きます。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="26"/>
        <source>/dev/kvm cannot be opened by this user: machines run in software emulation, much slower.</source>
        <translation>/dev/kvm をこのユーザーが開けません: マシンはソフトウェアエミュレーションで動くため、大幅に遅くなります。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="27"/>
        <source>No KVM: turn on virtualization (VT-x or AMD-V) in the firmware. Machines run in software emulation, much slower.</source>
        <translation>KVM がありません: ファームウェアで仮想化 (VT-x または AMD-V) を有効にしてください。マシンはソフトウェアエミュレーションで動くため、大幅に遅くなります。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="28"/>
        <source>OpenGL for Linux guests through virglrenderer, on the host&apos;s GPU.</source>
        <translation>Linux ゲスト向けに、ホストの GPU で virglrenderer を通して OpenGL を提供します。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="29"/>
        <source>No QEMU on this host has virglrenderer and off-screen rendering: guests get the Basic GPU.</source>
        <translation>このホストの QEMU はどれも virglrenderer とオフスクリーン描画を持っていません: ゲストにはベーシック GPU が渡されます。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="30"/>
        <source>No GPU render node can be opened by this user: guests get the Basic GPU.</source>
        <translation>このユーザーが開ける GPU レンダーノードがありません: ゲストにはベーシック GPU が渡されます。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="31"/>
        <source>Vulkan for Linux guests (Venus).</source>
        <translation>Linux ゲスト向けの Vulkan (Venus)。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="32"/>
        <source>No QEMU here has Venus: Linux guests get OpenGL but no Vulkan.</source>
        <translation>この QEMU には Venus がありません: Linux ゲストは OpenGL を使えますが、Vulkan は使えません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="33"/>
        <source>The CUBE device: guest agent, shared clipboard, display resizing, clean shutdowns.</source>
        <translation>CUBE デバイス: ゲストエージェント、クリップボード共有、画面サイズの追従、確実なシャットダウン。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="34"/>
        <source>No QEMU here has a vfio-user client (QEMU 10.1 or later): no guest agent.</source>
        <translation>vfio-user クライアントを持つ QEMU (10.1 以降) がありません: ゲストエージェントは使えません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="35"/>
        <source>No UEFI firmware: x86 machines boot with BIOS.</source>
        <translation>UEFI ファームウェアがありません: x86 マシンは BIOS で起動します。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="36"/>
        <source>Secure Boot, which Windows 11 needs.</source>
        <translation>セキュアブート (Windows 11 に必要)。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="37"/>
        <source>No UEFI firmware with Secure Boot.</source>
        <translation>セキュアブート対応の UEFI ファームウェアがありません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="38"/>
        <source>An emulated TPM 2.0 (swtpm), which Windows 11 needs.</source>
        <translation>エミュレートされた TPM 2.0 (swtpm、Windows 11 に必要)。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="39"/>
        <source>swtpm is not installed: no TPM.</source>
        <translation>swtpm がインストールされていません: TPM は使えません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="40"/>
        <source>User networking through passt: fast, and no privileges.</source>
        <translation>passt によるユーザーネットワーク: 高速で、特権も不要です。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="41"/>
        <source>passt is not installed: user networking goes through QEMU&apos;s slower slirp.</source>
        <translation>passt がインストールされていません: ユーザーネットワークは QEMU の低速な slirp を使います。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="42"/>
        <source>Neither passt nor slirp: machines have no user networking.</source>
        <translation>passt も slirp もありません: マシンはユーザーネットワークを使えません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="43"/>
        <source>Sound through PipeWire, PulseAudio or ALSA.</source>
        <translation>PipeWire、PulseAudio、ALSA によるサウンド。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="44"/>
        <source>No QEMU here has a sound driver for this desktop: guests are muted.</source>
        <translation>このデスクトップで使えるサウンドドライバーを持つ QEMU がありません: ゲストの音は出ません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="45"/>
        <source>QEMU&apos;s own window (zero-copy 3D).</source>
        <translation>QEMU 自身のウィンドウ (コピーなしの 3D 表示)。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="46"/>
        <source>QEMU&apos;s own window is not available (no GTK display).</source>
        <translation>QEMU 自身のウィンドウは使えません (GTK ディスプレイがありません)。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="47"/>
        <source>Disk images, snapshots and copies.</source>
        <translation>ディスクイメージ、スナップショット、複製。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="48"/>
        <source>qemu-img is not installed: disks cannot be created.</source>
        <translation>qemu-img がインストールされていません: ディスクを作成できません。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="49"/>
        <source>PCI devices (GPUs…) can be passed through.</source>
        <translation>PCI デバイス (GPU など) をパススルーできます。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="50"/>
        <source>The IOMMU is off: turn on VT-d or AMD-Vi in the firmware, and boot with intel_iommu=on or amd_iommu=on.</source>
        <translation>IOMMU がオフです: ファームウェアで VT-d または AMD-Vi を有効にし、intel_iommu=on または amd_iommu=on を付けて起動してください。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="51"/>
        <source>Fast tap networking in the kernel.</source>
        <translation>カーネル内の高速な tap ネットワーク。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="52"/>
        <source>/dev/vhost-net cannot be opened: tap networking is slower.</source>
        <translation>/dev/vhost-net を開けません: tap ネットワークが遅くなります。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="53"/>
        <source>The guest tools CD (cube-guest-tools.iso) was not found: put it in /usr/share/virtualcube or beside vcubed.</source>
        <translation>ゲストツール CD (cube-guest-tools.iso) が見つかりません: /usr/share/virtualcube か vcubed と同じ場所に置いてください。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="54"/>
        <source>Install QEMU.</source>
        <translation>QEMU をインストールします。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="55"/>
        <source>Install qemu-img, for disk images.</source>
        <translation>ディスクイメージ用の qemu-img をインストールします。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="56"/>
        <source>Install 3D graphics for the guest (virglrenderer and QEMU&apos;s OpenGL parts).</source>
        <translation>ゲスト用の 3D グラフィックス (virglrenderer と QEMU の OpenGL 部品) をインストールします。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="57"/>
        <source>Install UEFI firmware.</source>
        <translation>UEFI ファームウェアをインストールします。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="58"/>
        <source>Install an emulated TPM (Windows 11 needs it).</source>
        <translation>エミュレート TPM (Windows 11 に必要) をインストールします。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="59"/>
        <source>Install user-mode networking (passt).</source>
        <translation>ユーザーモードネットワーク (passt) をインストールします。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="60"/>
        <source>Install QEMU&apos;s sound drivers for PipeWire and PulseAudio.</source>
        <translation>QEMU の PipeWire・PulseAudio 用サウンドドライバーをインストールします。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="61"/>
        <source>Install QEMU&apos;s own window (GTK).</source>
        <translation>QEMU 自身のウィンドウ (GTK) をインストールします。</translation>
    </message>
    <message>
        <location filename="../qml/EngineStrings.js" line="62"/>
        <source>Update QEMU to 10.1 or later (the CUBE device needs its vfio-user client).</source>
        <translation>QEMU を 10.1 以降に更新します (CUBE デバイスには vfio-user クライアントが必要です)。</translation>
    </message>
</context>
<context>
    <name>EngineClient</name>
    <message>
        <location filename="../src/engineclient.cpp" line="55"/>
        <source>Reconnecting to the engine…</source>
        <translation>エンジンに再接続しています…</translation>
    </message>
    <message>
        <location filename="../src/engineclient.cpp" line="65"/>
        <source>Connecting to the engine…</source>
        <translation>エンジンに接続しています…</translation>
    </message>
    <message>
        <location filename="../src/engineclient.cpp" line="83"/>
        <source>The engine (vcubed) was not found. Is VirtualCUBE installed?</source>
        <translation>エンジン (vcubed) が見つかりません。VirtualCUBE はインストールされていますか?</translation>
    </message>
    <message>
        <location filename="../src/engineclient.cpp" line="87"/>
        <source>Starting the engine…</source>
        <translation>エンジンを起動しています…</translation>
    </message>
    <message>
        <location filename="../src/engineclient.cpp" line="89"/>
        <source>Cannot reach the engine: %1</source>
        <translation>エンジンに接続できません: %1</translation>
    </message>
</context>
<context>
    <name>EngineConnection</name>
    <message>
        <location filename="../src/engineconnection.cpp" line="11"/>
        <source>The connection to the engine was lost.</source>
        <translation>エンジンとの接続が切れました。</translation>
    </message>
    <message>
        <location filename="../src/engineconnection.cpp" line="58"/>
        <source>The engine is not connected.</source>
        <translation>エンジンに接続されていません。</translation>
    </message>
</context>
<context>
    <name>FixMessage</name>
    <message>
        <location filename="../qml/FixMessage.qml" line="25"/>
        <source>Install</source>
        <translation>インストール</translation>
    </message>
    <message>
        <location filename="../qml/FixMessage.qml" line="31"/>
        <source>Copy command</source>
        <translation>コマンドをコピー</translation>
    </message>
</context>
<context>
    <name>HostPage</name>
    <message>
        <location filename="../qml/HostPage.qml" line="13"/>
        <source>Host Setup</source>
        <translation>ホストの設定</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="19"/>
        <source>Check again</source>
        <translation>再確認</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="42"/>
        <source>This computer</source>
        <translation>このコンピューター</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="47"/>
        <source>Linux %1 · %2</source>
        <translation>Linux %1 · %2</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="52"/>
        <source>%1 CPUs · %2 of memory</source>
        <translation>CPU %1 個 · メモリー %2</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="57"/>
        <source>What machines can use</source>
        <translation>マシンが使えるもの</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="63"/>
        <source>Install everything missing</source>
        <translation>足りないものをすべてインストール</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="64"/>
        <source>Through %1; you may be asked for your password.</source>
        <translation>%1 を使います。パスワードを求められることがあります。</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="64"/>
        <source>No package manager VirtualCUBE can use was found: copy the commands below.</source>
        <translation>VirtualCUBE が使えるパッケージマネージャーが見つかりません: 下のコマンドをコピーして実行してください。</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="76"/>
        <source>QEMU</source>
        <translation>QEMU</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="77"/>
        <source>Hardware acceleration (KVM)</source>
        <translation>ハードウェア支援 (KVM)</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="78"/>
        <source>3D graphics</source>
        <translation>3D グラフィックス</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="79"/>
        <source>Vulkan in the guest</source>
        <translation>ゲストでの Vulkan</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="80"/>
        <source>Guest integration (CUBE device)</source>
        <translation>ゲスト統合 (CUBE デバイス)</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="81"/>
        <source>UEFI firmware</source>
        <translation>UEFI ファームウェア</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="82"/>
        <source>Secure Boot</source>
        <translation>セキュアブート</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="83"/>
        <source>TPM</source>
        <translation>TPM</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="84"/>
        <source>Networking</source>
        <translation>ネットワーク</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="85"/>
        <source>Sound</source>
        <translation>サウンド</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="86"/>
        <source>QEMU&apos;s own window</source>
        <translation>QEMU 自身のウィンドウ</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="87"/>
        <source>Disk images</source>
        <translation>ディスクイメージ</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="88"/>
        <source>PCI passthrough</source>
        <translation>PCI パススルー</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="89"/>
        <source>Fast tap networking</source>
        <translation>高速な tap ネットワーク</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="90"/>
        <source>Guest tools CD</source>
        <translation>ゲストツール CD</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="106"/>
        <source>Copy command</source>
        <translation>コマンドをコピー</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="116"/>
        <source>Fix</source>
        <translation>修正</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="116"/>
        <source>Install</source>
        <translation>インストール</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="125"/>
        <source>QEMU on this host</source>
        <translation>このホストの QEMU</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="132"/>
        <source>(default)</source>
        <translation>(既定)</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="139"/>
        <source>Each machine starts with the QEMU that gives it the most of what it asks for.</source>
        <translation>各マシンは、求めるものを最も多く提供できる QEMU で起動します。</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="146"/>
        <source>GPUs</source>
        <translation>GPU</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="154"/>
        <source>ready to pass through</source>
        <translation>パススルーの準備完了</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="154"/>
        <source>shows the host&apos;s screen</source>
        <translation>ホストの画面を表示中</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="162"/>
        <source>Render node (%1)</source>
        <translation>レンダーノード (%1)</translation>
    </message>
    <message>
        <location filename="../qml/HostPage.qml" line="162"/>
        <source>Render node (%1), not open to this user</source>
        <translation>レンダーノード (%1)、このユーザーは開けません</translation>
    </message>
</context>
<context>
    <name>HostState</name>
    <message>
        <location filename="../qml/HostState.qml" line="52"/>
        <source>Installing…</source>
        <translation>インストールしています…</translation>
    </message>
    <message>
        <location filename="../qml/HostState.qml" line="60"/>
        <source>Installed. Log out and back in for the new group to apply.</source>
        <translation>インストールしました。新しいグループを反映するには、一度ログアウトしてください。</translation>
    </message>
    <message>
        <location filename="../qml/HostState.qml" line="60"/>
        <source>Installed. Machines get it at their next start.</source>
        <translation>インストールしました。各マシンの次回起動から使われます。</translation>
    </message>
</context>
<context>
    <name>LibraryPage</name>
    <message>
        <location filename="../qml/LibraryPage.qml" line="16"/>
        <source>Machines</source>
        <translation>マシン</translation>
    </message>
    <message>
        <location filename="../qml/LibraryPage.qml" line="20"/>
        <source>New</source>
        <translation>新規</translation>
    </message>
    <message>
        <location filename="../qml/LibraryPage.qml" line="22"/>
        <source>Create a machine (Ctrl+N)</source>
        <translation>マシンを作成 (Ctrl+N)</translation>
    </message>
    <message>
        <location filename="../qml/LibraryPage.qml" line="26"/>
        <source>Host Setup</source>
        <translation>ホストの設定</translation>
    </message>
    <message numerus="yes">
        <location filename="../qml/LibraryPage.qml" line="29"/>
        <source>%n thing(s) this host could add</source>
        <translation>
            <numerusform>このホストに追加できるものが %n 件あります</numerusform>
        </translation>
    </message>
    <message>
        <location filename="../qml/LibraryPage.qml" line="29"/>
        <source>What this host can do</source>
        <translation>このホストでできること</translation>
    </message>
    <message numerus="yes">
        <location filename="../qml/LibraryPage.qml" line="40"/>
        <source>%n part(s) to install for some features</source>
        <translation>
            <numerusform>追加できる機能: %n 件</numerusform>
        </translation>
    </message>
    <message>
        <location filename="../qml/LibraryPage.qml" line="63"/>
        <source>No machines yet</source>
        <translation>マシンはまだありません</translation>
    </message>
    <message>
        <location filename="../qml/LibraryPage.qml" line="64"/>
        <source>Create one, then start it with an installer ISO.</source>
        <translation>マシンを作成し、インストーラーの ISO で起動しましょう。</translation>
    </message>
    <message>
        <location filename="../qml/LibraryPage.qml" line="66"/>
        <source>New Machine…</source>
        <translation>新しいマシン…</translation>
    </message>
</context>
<context>
    <name>LogView</name>
    <message>
        <location filename="../qml/LogView.qml" line="19"/>
        <source>Nothing logged yet.</source>
        <translation>まだ何も記録されていません。</translation>
    </message>
    <message>
        <location filename="../qml/LogView.qml" line="54"/>
        <source>Follow</source>
        <translation>追従</translation>
    </message>
    <message>
        <location filename="../qml/LogView.qml" line="61"/>
        <source>Copy</source>
        <translation>コピー</translation>
    </message>
    <message>
        <location filename="../qml/LogView.qml" line="66"/>
        <source>Refresh</source>
        <translation>更新</translation>
    </message>
</context>
<context>
    <name>MachineDelegate</name>
    <message>
        <location filename="../qml/MachineDelegate.qml" line="79"/>
        <source>Its configuration cannot be read</source>
        <translation>設定ファイルを読み込めません</translation>
    </message>
    <message>
        <location filename="../qml/MachineDelegate.qml" line="82"/>
        <source>CPU %1</source>
        <translation>CPU %1</translation>
    </message>
    <message>
        <location filename="../qml/MachineDelegate.qml" line="86"/>
        <source>%1 · %2 CPUs · %3</source>
        <translation>%1 · CPU %2 個 · %3</translation>
    </message>
</context>
<context>
    <name>MachinePage</name>
    <message>
        <location filename="../qml/MachinePage.qml" line="74"/>
        <source>Start</source>
        <translation>起動</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="81"/>
        <source>Shut Down</source>
        <translation>シャットダウン</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="85"/>
        <source>Ask the guest to shut down</source>
        <translation>ゲストにシャットダウンを要求します</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="89"/>
        <source>Resume</source>
        <translation>再開</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="89"/>
        <source>Pause</source>
        <translation>一時停止</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="96"/>
        <source>Restart</source>
        <translation>再起動</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="103"/>
        <source>Reset</source>
        <translation>リセット</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="110"/>
        <source>Turn Off</source>
        <translation>電源を切る</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="114"/>
        <source>Turn it off at once, like pulling the plug</source>
        <translation>電源プラグを抜くように、すぐに停止します</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="122"/>
        <source>Open in a Window</source>
        <translation>別ウィンドウで開く</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="129"/>
        <source>Duplicate…</source>
        <translation>複製…</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="136"/>
        <source>Delete…</source>
        <translation>削除…</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="147"/>
        <source>Screen</source>
        <translation>画面</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="152"/>
        <source>Overview</source>
        <translation>概要</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="157"/>
        <source>Settings</source>
        <translation>設定</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="162"/>
        <source>Snapshots</source>
        <translation>スナップショット</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="167"/>
        <source>Log</source>
        <translation>ログ</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="211"/>
        <source>Delete %1?</source>
        <translation>%1 を削除しますか?</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="212"/>
        <source>Its disks, UEFI variables and TPM are deleted with it. This cannot be undone.</source>
        <translation>ディスク、UEFI 変数、TPM も一緒に削除されます。元に戻せません。</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="215"/>
        <source>Delete</source>
        <translation>削除</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="228"/>
        <source>Duplicate %1</source>
        <translation>%1 を複製</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="234"/>
        <source>%1 copy</source>
        <translation>%1 のコピー</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="238"/>
        <source>Linked copy (fast and small; the original&apos;s disks must then stay as they are)</source>
        <translation>リンクされたコピー (高速で小さいが、元のディスクを変更してはいけなくなります)</translation>
    </message>
    <message>
        <location filename="../qml/MachinePage.qml" line="242"/>
        <source>Duplicate</source>
        <translation>複製</translation>
    </message>
</context>
<context>
    <name>Main</name>
    <message>
        <location filename="../qml/Main.qml" line="45"/>
        <source>New Machine…</source>
        <translation>新しいマシン…</translation>
    </message>
    <message>
        <location filename="../qml/Main.qml" line="51"/>
        <source>Host Setup</source>
        <translation>ホストの設定</translation>
    </message>
    <message>
        <location filename="../qml/Main.qml" line="56"/>
        <location filename="../qml/Main.qml" line="185"/>
        <source>About VirtualCUBE</source>
        <translation>VirtualCUBE について</translation>
    </message>
    <message>
        <location filename="../qml/Main.qml" line="61"/>
        <source>Quit</source>
        <translation>終了</translation>
    </message>
    <message>
        <location filename="../qml/Main.qml" line="101"/>
        <source>No machine is called %1.</source>
        <translation>%1 という名前のマシンはありません。</translation>
    </message>
    <message>
        <location filename="../qml/Main.qml" line="174"/>
        <source>Connecting to the VirtualCUBE engine</source>
        <translation>VirtualCUBE エンジンに接続しています</translation>
    </message>
    <message>
        <location filename="../qml/Main.qml" line="205"/>
        <source>Virtual machines for Linux, on QEMU and KVM.</source>
        <translation>QEMU と KVM で動く、Linux 向けの仮想マシン。</translation>
    </message>
    <message>
        <location filename="../qml/Main.qml" line="210"/>
        <source>Engine %1, process %2</source>
        <translation>エンジン %1、プロセス %2</translation>
    </message>
</context>
<context>
    <name>NewMachinePage</name>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="17"/>
        <source>New Machine</source>
        <translation>新しいマシン</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="69"/>
        <source>Cancel</source>
        <translation>キャンセル</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="86"/>
        <source>System</source>
        <translation>システム</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="91"/>
        <source>Choose an installer ISO…</source>
        <translation>インストーラーの ISO を選択…</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="92"/>
        <source>Optional: you can add one later.</source>
        <translation>省略可能: あとから追加できます。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="98"/>
        <source>Name</source>
        <translation>名前</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="99"/>
        <source>My machine</source>
        <translation>マイマシン</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="103"/>
        <source>Linux</source>
        <translation>Linux</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="104"/>
        <source>Fast virtio devices, 3D graphics.</source>
        <translation>高速な virtio デバイスと 3D グラフィックス。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="109"/>
        <source>Windows</source>
        <translation>Windows</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="110"/>
        <source>Devices its installer has drivers for, Secure Boot and a TPM for Windows 11, Hyper-V enlightenments.</source>
        <translation>インストーラーにドライバーがあるデバイス、Windows 11 向けのセキュアブートと TPM、Hyper-V 拡張。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="115"/>
        <source>Other</source>
        <translation>その他</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="116"/>
        <source>Devices every system can use.</source>
        <translation>どのシステムでも使えるデバイス。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="123"/>
        <source>Hardware</source>
        <translation>ハードウェア</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="128"/>
        <source>Virtual CPUs</source>
        <translation>仮想 CPU</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="129"/>
        <location filename="../qml/NewMachinePage.qml" line="138"/>
        <source>The host has %1.</source>
        <translation>ホストには %1 あります。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="137"/>
        <source>Memory (GiB)</source>
        <translation>メモリー (GiB)</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="146"/>
        <source>Use an existing disk image</source>
        <translation>既存のディスクイメージを使う</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="151"/>
        <source>Disk (GiB)</source>
        <translation>ディスク (GiB)</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="152"/>
        <source>It takes only the space the guest uses. 0 for no disk.</source>
        <translation>ゲストが使った分だけ容量を消費します。0 でディスクなし。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="160"/>
        <source>Choose a disk image…</source>
        <translation>ディスクイメージを選択…</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="167"/>
        <source>Copy it into the machine</source>
        <translation>マシンの中にコピーする</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="168"/>
        <source>Else the machine uses it where it is.</source>
        <translation>コピーしない場合、マシンは元の場所のイメージを使います。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="173"/>
        <source>Before you start</source>
        <translation>始める前に</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="181"/>
        <source>Windows needs drivers for virtio devices</source>
        <translation>Windows には virtio デバイス用のドライバーが必要です</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="182"/>
        <source>Its installer finds the disk (NVMe) and network (e1000e) VirtualCUBE gives it. Install the guest tools afterwards, from the CD in the machine.</source>
        <translation>インストーラーは VirtualCUBE が渡すディスク (NVMe) とネットワーク (e1000e) を認識します。インストール後に、マシンの CD からゲストツールをインストールしてください。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="192"/>
        <source>Secure Boot</source>
        <translation>セキュアブート</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="193"/>
        <source>The guest tools&apos; driver is test-signed for now: Windows loads it only with Secure Boot off and test signing on (bcdedit /set testsigning on). Windows 11&apos;s installer checks for Secure Boot; if it refuses to go on, leave this on and turn Secure Boot off in the machine&apos;s settings once Windows is installed, before the guest tools.</source>
        <translation>ゲストツールのドライバーは現在テスト署名のため、Windows はセキュアブートがオフでテスト署名がオン (bcdedit /set testsigning on) のときにだけ読み込みます。Windows 11 のインストーラーはセキュアブートを確認します。先へ進めない場合は、これをオンのままにして、Windows のインストール後、ゲストツールの前にマシンの設定でセキュアブートをオフにしてください。</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="198"/>
        <source>Start it when it is made</source>
        <translation>作成したら起動する</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="203"/>
        <source>Creating…</source>
        <translation>作成しています…</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="203"/>
        <source>Create</source>
        <translation>作成</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="211"/>
        <source>Choose an installer ISO</source>
        <translation>インストーラーの ISO を選択</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="212"/>
        <source>Disc images (*.iso *.img)</source>
        <translation>ディスクイメージ (*.iso *.img)</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="212"/>
        <location filename="../qml/NewMachinePage.qml" line="223"/>
        <source>All files (*)</source>
        <translation>すべてのファイル (*)</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="222"/>
        <source>Choose a disk image</source>
        <translation>ディスクイメージを選択</translation>
    </message>
    <message>
        <location filename="../qml/NewMachinePage.qml" line="223"/>
        <source>Disk images (*.qcow2 *.img *.raw)</source>
        <translation>ディスクイメージ (*.qcow2 *.img *.raw)</translation>
    </message>
</context>
<context>
    <name>OverviewView</name>
    <message>
        <location filename="../qml/OverviewView.qml" line="63"/>
        <source>Status</source>
        <translation>状態</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="70"/>
        <source>up %1</source>
        <translation>稼働 %1</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="71"/>
        <source>software emulation (no KVM): slow</source>
        <translation>ソフトウェアエミュレーション (KVM なし): 低速</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="83"/>
        <source>CPU %1 of one core</source>
        <translation>CPU 使用率 %1 (1 コア比)</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="98"/>
        <source>Memory</source>
        <translation>メモリー</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="102"/>
        <source>%1 of %2</source>
        <translation>%1 / %2</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="109"/>
        <source>Disk</source>
        <translation>ディスク</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="113"/>
        <source>read %1, write %2</source>
        <translation>読み込み %1、書き込み %2</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="122"/>
        <location filename="../qml/OverviewView.qml" line="137"/>
        <source>Guest</source>
        <translation>ゲスト</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="130"/>
        <source>No guest agent</source>
        <translation>ゲストエージェントなし</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="131"/>
        <source>Install the guest tools in the guest, from the VirtualCUBE Guest Tools CD in its drive: they share the clipboard, fit the screen to the window and shut down cleanly.</source>
        <translation>ドライブに入っている VirtualCUBE ゲストツール CD から、ゲストにゲストツールをインストールしてください。クリップボードの共有、ウィンドウに合わせた画面サイズ、確実なシャットダウンが使えるようになります。</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="145"/>
        <source>Addresses (click to copy)</source>
        <translation>アドレス (クリックでコピー)</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="148"/>
        <source>Copied %1</source>
        <translation>%1 をコピーしました</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="161"/>
        <source>Hardware</source>
        <translation>ハードウェア</translation>
    </message>
    <message numerus="yes">
        <location filename="../qml/OverviewView.qml" line="166"/>
        <source>%n virtual CPU(s)</source>
        <translation>
            <numerusform>仮想 CPU %n 個</numerusform>
        </translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="172"/>
        <source>%1 of memory</source>
        <translation>メモリー %1</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="180"/>
        <source>3D graphics with Vulkan</source>
        <translation>3D グラフィックス (Vulkan 対応)</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="180"/>
        <source>3D graphics</source>
        <translation>3D グラフィックス</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="181"/>
        <source>A passed-through GPU</source>
        <translation>パススルーした GPU</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="182"/>
        <source>Basic graphics</source>
        <translation>ベーシックグラフィックス</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="185"/>
        <source>This host has no 3D yet: the machine runs with Basic graphics until it does.</source>
        <translation>このホストではまだ 3D を使えません: 使えるようになるまで、マシンはベーシックグラフィックスで動きます。</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="197"/>
        <source>Disk %1: %2</source>
        <translation>ディスク %1: %2</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="198"/>
        <source>%1 used · %2</source>
        <translation>%1 使用 · %2</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="198"/>
        <source>Missing: %1</source>
        <translation>見つかりません: %1</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="221"/>
        <source>Running</source>
        <translation>実行中</translation>
    </message>
    <message>
        <location filename="../qml/OverviewView.qml" line="228"/>
        <source>Process %1</source>
        <translation>プロセス %1</translation>
    </message>
</context>
<context>
    <name>ScreenView</name>
    <message>
        <location filename="../qml/ScreenView.qml" line="43"/>
        <source>Host Setup</source>
        <translation>ホストの設定</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="68"/>
        <source>The keyboard is the host&apos;s again. Click the screen to give it back.</source>
        <translation>キーボードをホストに戻しました。画面をクリックすると再びゲストに渡します。</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="83"/>
        <source>Starting…</source>
        <translation>起動しています…</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="84"/>
        <source>The machine stopped</source>
        <translation>マシンが停止しました</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="84"/>
        <source>The machine is off</source>
        <translation>マシンの電源はオフです</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="85"/>
        <source>The screen is in QEMU&apos;s window</source>
        <translation>画面は QEMU のウィンドウに表示されています</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="85"/>
        <source>This machine has no screen</source>
        <translation>このマシンには画面がありません</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="86"/>
        <source>Waiting for the screen…</source>
        <translation>画面を待っています…</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="86"/>
        <source>Connecting to the screen…</source>
        <translation>画面に接続しています…</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="91"/>
        <source>Start</source>
        <translation>起動</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="125"/>
        <source>captured by the guest agent</source>
        <translation>ゲストエージェントがキャプチャー</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="126"/>
        <source>Ctrl+Alt+G releases the keyboard</source>
        <translation>Ctrl+Alt+G でキーボードを解放</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="126"/>
        <source>Click the screen to type in the guest</source>
        <translation>画面をクリックするとゲストに入力できます</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="133"/>
        <source>Resize the guest</source>
        <translation>ゲストの解像度を合わせる</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="133"/>
        <source>Scale</source>
        <translation>拡大縮小</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="133"/>
        <source>Actual size</source>
        <translation>実寸</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="135"/>
        <source>How the screen fits the window</source>
        <translation>画面をウィンドウに合わせる方法</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="140"/>
        <source>Keys</source>
        <translation>キー</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="142"/>
        <source>Send keys the host would take</source>
        <translation>ホストが受け取ってしまうキーを送る</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="164"/>
        <source>Print Screen</source>
        <translation>Print Screen</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="168"/>
        <source>Super (Windows key)</source>
        <translation>Super (Windows キー)</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="184"/>
        <source>Screenshot</source>
        <translation>スクリーンショット</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="186"/>
        <source>Save the screen to Pictures</source>
        <translation>画面をピクチャフォルダーに保存</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="192"/>
        <source>Saved %1</source>
        <translation>%1 に保存しました</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="193"/>
        <source>The screenshot could not be saved.</source>
        <translation>スクリーンショットを保存できませんでした。</translation>
    </message>
    <message>
        <location filename="../qml/ScreenView.qml" line="198"/>
        <source>Open in a Window</source>
        <translation>別ウィンドウで開く</translation>
    </message>
</context>
<context>
    <name>ScreenWindow</name>
    <message>
        <location filename="../qml/ScreenWindow.qml" line="51"/>
        <source>Waiting for the screen…</source>
        <translation>画面を待っています…</translation>
    </message>
    <message>
        <location filename="../qml/ScreenWindow.qml" line="51"/>
        <source>The machine is off</source>
        <translation>マシンの電源はオフです</translation>
    </message>
    <message>
        <location filename="../qml/ScreenWindow.qml" line="86"/>
        <source>Leave full screen</source>
        <translation>全画面表示を終了</translation>
    </message>
    <message>
        <location filename="../qml/ScreenWindow.qml" line="86"/>
        <source>Full screen</source>
        <translation>全画面表示</translation>
    </message>
    <message>
        <location filename="../qml/ScreenWindow.qml" line="98"/>
        <source>Hide</source>
        <translation>隠す</translation>
    </message>
</context>
<context>
    <name>SettingsView</name>
    <message>
        <location filename="../qml/SettingsView.qml" line="98"/>
        <source>Linux</source>
        <translation>Linux</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="98"/>
        <source>Windows</source>
        <translation>Windows</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="98"/>
        <source>Other</source>
        <translation>その他</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="99"/>
        <location filename="../qml/SettingsView.qml" line="575"/>
        <source>virtio (fastest)</source>
        <translation>virtio (最速)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="99"/>
        <source>NVMe (Windows installers)</source>
        <translation>NVMe (Windows インストーラー向け)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="99"/>
        <source>SATA (any guest)</source>
        <translation>SATA (すべてのゲスト向け)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="100"/>
        <source>None (direct, safe)</source>
        <translation>なし (ダイレクト、安全)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="100"/>
        <source>Write back</source>
        <translation>ライトバック</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="100"/>
        <source>Unsafe (ignores flushes)</source>
        <translation>安全でない (フラッシュを無視)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="101"/>
        <source>Basic (2D, any guest)</source>
        <translation>ベーシック (2D、すべてのゲスト)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="101"/>
        <source>3D (virgl, Linux guests)</source>
        <translation>3D (virgl、Linux ゲスト)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="101"/>
        <source>Passthrough (a host GPU)</source>
        <translation>パススルー (ホストの GPU)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="102"/>
        <source>In VirtualCUBE</source>
        <translation>VirtualCUBE 内</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="102"/>
        <source>In QEMU&apos;s own window</source>
        <translation>QEMU 自身のウィンドウ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="102"/>
        <location filename="../qml/SettingsView.qml" line="104"/>
        <location filename="../qml/SettingsView.qml" line="741"/>
        <source>None</source>
        <translation>なし</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="120"/>
        <source>Saved. The machine runs with its old settings until it is restarted.</source>
        <translation>保存しました。再起動するまで、マシンは以前の設定で動きます。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="138"/>
        <source>General</source>
        <translation>一般</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="142"/>
        <source>Name</source>
        <translation>名前</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="148"/>
        <source>Description</source>
        <translation>説明</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="150"/>
        <source>A note for yourself</source>
        <translation>自分用のメモ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="155"/>
        <source>Operating system</source>
        <translation>オペレーティングシステム</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="156"/>
        <source>Chooses devices its installer has drivers for.</source>
        <translation>インストーラーにドライバーがあるデバイスを選びます。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="165"/>
        <source>Start with the engine</source>
        <translation>エンジンと一緒に起動</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="166"/>
        <source>When you log in (with the engine&apos;s user service enabled).</source>
        <translation>ログイン時に起動します (エンジンのユーザーサービスが有効な場合)。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="174"/>
        <source>Processor and memory</source>
        <translation>プロセッサーとメモリー</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="178"/>
        <source>Virtual CPUs</source>
        <translation>仮想 CPU</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="179"/>
        <location filename="../qml/SettingsView.qml" line="217"/>
        <source>The host has %1.</source>
        <translation>ホストには %1 あります。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="191"/>
        <source>Two threads per core</source>
        <translation>1 コアあたり 2 スレッド</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="192"/>
        <source>Matches host cores pinned in pairs (SMT).</source>
        <translation>ホストのコアをペアで割り当てる場合に合わせます (SMT)。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="199"/>
        <source>CPU model</source>
        <translation>CPU モデル</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="206"/>
        <source>Pin to host CPUs</source>
        <translation>ホスト CPU に固定</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="208"/>
        <source>None (one host CPU per virtual CPU, e.g. 2, 3, 4, 5)</source>
        <translation>なし (仮想 CPU ごとにホスト CPU を 1 つ。例: 2, 3, 4, 5)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="216"/>
        <source>Memory (MiB)</source>
        <translation>メモリー (MiB)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="226"/>
        <source>Huge pages</source>
        <translation>Huge Pages</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="227"/>
        <source>Faster memory; reserve them on the host first.</source>
        <translation>メモリーが速くなります。先にホストで予約してください。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="232"/>
        <source>Allocate all memory at start</source>
        <translation>起動時にすべてのメモリーを確保</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="237"/>
        <source>Give unused memory back to the host</source>
        <translation>使っていないメモリーをホストに返す</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="238"/>
        <source>Through a balloon device.</source>
        <translation>バルーンデバイスを使います。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="246"/>
        <source>Firmware and security</source>
        <translation>ファームウェアとセキュリティ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="250"/>
        <source>Firmware</source>
        <translation>ファームウェア</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="266"/>
        <source>Secure Boot</source>
        <translation>セキュアブート</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="268"/>
        <source>Windows 11&apos;s installer checks for it. Turn it off to install the guest tools: their driver is test-signed for now, and Windows loads it only with Secure Boot off and test signing on.</source>
        <translation>Windows 11 のインストーラーが確認します。ゲストツールをインストールするにはオフにしてください。ドライバーは現在テスト署名のため、Windows はセキュアブートがオフでテスト署名がオンのときにだけ読み込みます。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="269"/>
        <source>Windows 11 needs it.</source>
        <translation>Windows 11 に必要です。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="280"/>
        <source>TPM 2.0</source>
        <translation>TPM 2.0</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="281"/>
        <source>An emulated TPM; Windows 11 needs it.</source>
        <translation>エミュレートされた TPM。Windows 11 に必要です。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="293"/>
        <source>Graphics and display</source>
        <translation>グラフィックスと表示</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="297"/>
        <source>Graphics</source>
        <translation>グラフィックス</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="312"/>
        <source>Windows has no driver for virtio-gpu&apos;s 3D: it shows the Basic display. Pass a GPU through for 3D in Windows.</source>
        <translation>Windows には virtio-gpu の 3D ドライバーがないため、ベーシック表示になります。Windows で 3D を使うには GPU をパススルーしてください。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="318"/>
        <source>Choose the GPU under PCI devices below.</source>
        <translation>下の「PCI デバイス」で GPU を選んでください。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="323"/>
        <source>Vulkan (Venus)</source>
        <translation>Vulkan (Venus)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="324"/>
        <source>Vulkan, and OpenGL and OpenCL on top of it, for Linux guests with Mesa.</source>
        <translation>Mesa を使う Linux ゲスト向けに、Vulkan と、その上で動く OpenGL・OpenCL を提供します。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="334"/>
        <source>GPU memory for the guest</source>
        <translation>ゲスト用の GPU メモリー</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="335"/>
        <source>Host memory for blob resources (Venus needs some).</source>
        <translation>blob リソース用のホストメモリー (Venus に必要)。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="345"/>
        <source>Render on</source>
        <translation>描画に使う GPU</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="346"/>
        <location filename="../qml/SettingsView.qml" line="835"/>
        <source>Automatic</source>
        <translation>自動</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="355"/>
        <source>Show the screen</source>
        <translation>画面の表示先</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="372"/>
        <source>Resolution at start</source>
        <translation>起動時の解像度</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="403"/>
        <source>Disks</source>
        <translation>ディスク</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="417"/>
        <source>Disk %1</source>
        <translation>ディスク %1</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="423"/>
        <source>Grow…</source>
        <translation>拡張…</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="432"/>
        <source>Remove…</source>
        <translation>取り外す…</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="442"/>
        <source>Connected as</source>
        <translation>接続方式</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="450"/>
        <source>Cache</source>
        <translation>キャッシュ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="458"/>
        <source>Pass discards through (TRIM)</source>
        <translation>Discard (TRIM) を通す</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="463"/>
        <source>Read only</source>
        <translation>読み取り専用</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="472"/>
        <source>Add a disk…</source>
        <translation>ディスクを追加…</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="474"/>
        <source>Shut the machine down to add disks.</source>
        <translation>ディスクを追加するにはマシンをシャットダウンしてください。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="480"/>
        <source>CD and DVD drives</source>
        <translation>CD/DVD ドライブ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="499"/>
        <source>Change…</source>
        <translation>変更…</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="507"/>
        <source>Eject</source>
        <translation>取り出す</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="507"/>
        <location filename="../qml/SettingsView.qml" line="1000"/>
        <source>Remove</source>
        <translation>取り外す</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="517"/>
        <source>Add an ISO…</source>
        <translation>ISO を追加…</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="528"/>
        <source>Network</source>
        <translation>ネットワーク</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="538"/>
        <source>User (NAT, no setup)</source>
        <translation>ユーザー (NAT、設定不要)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="538"/>
        <location filename="../qml/SettingsView.qml" line="561"/>
        <source>Bridge</source>
        <translation>ブリッジ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="538"/>
        <location filename="../qml/SettingsView.qml" line="568"/>
        <source>Tap device</source>
        <translation>tap デバイス</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="543"/>
        <source>Adapter %1</source>
        <translation>アダプター %1</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="574"/>
        <source>Model</source>
        <translation>モデル</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="575"/>
        <source>Intel e1000e (Windows installers)</source>
        <translation>Intel e1000e (Windows インストーラー向け)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="584"/>
        <source>Remove this adapter</source>
        <translation>このアダプターを削除</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="596"/>
        <source>Add a network adapter</source>
        <translation>ネットワークアダプターを追加</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="607"/>
        <location filename="../qml/SettingsView.qml" line="611"/>
        <source>Sound</source>
        <translation>サウンド</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="621"/>
        <source>Play through</source>
        <translation>再生先</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="630"/>
        <source>Microphone</source>
        <translation>マイク</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="631"/>
        <source>Give the guest the host&apos;s microphone.</source>
        <translation>ホストのマイクをゲストに渡します。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="639"/>
        <source>USB devices</source>
        <translation>USB デバイス</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="644"/>
        <source>No USB devices found.</source>
        <translation>USB デバイスが見つかりません。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="653"/>
        <source>plugged in now</source>
        <translation>現在接続中</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="662"/>
        <source>Unplug</source>
        <translation>取り外す</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="662"/>
        <source>Plug in now</source>
        <translation>今すぐ接続</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="669"/>
        <source>Look again</source>
        <translation>再検出</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="676"/>
        <source>PCI devices (passthrough)</source>
        <translation>PCI デバイス (パススルー)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="684"/>
        <source>Show every device</source>
        <translation>すべてのデバイスを表示</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="685"/>
        <source>Only GPUs and devices chosen are listed otherwise.</source>
        <translation>オフの場合は GPU と選択済みのデバイスだけを表示します。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="699"/>
        <source>IOMMU group %1</source>
        <translation>IOMMU グループ %1</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="701"/>
        <source>the host uses it</source>
        <translation>ホストが使用中</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="716"/>
        <source>The host is using this device (its screen or disks): while the machine runs, the host goes without it.</source>
        <translation>ホストがこのデバイス (画面やディスク) を使っています: マシンの実行中、ホストはこのデバイスを使えなくなります。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="720"/>
        <source>Primary display adapter</source>
        <translation>プライマリディスプレイアダプター</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="721"/>
        <source>For GPUs that must show the firmware&apos;s screens.</source>
        <translation>ファームウェアの画面を表示する必要がある GPU 向け。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="735"/>
        <source>Camera</source>
        <translation>カメラ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="739"/>
        <source>Host camera for the guest</source>
        <translation>ゲストに渡すホストのカメラ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="740"/>
        <source>Through the guest agent (Linux guests). For Windows, pass the camera through as a USB device.</source>
        <translation>ゲストエージェント経由 (Linux ゲスト)。Windows では、カメラを USB デバイスとしてパススルーしてください。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="759"/>
        <source>Guest integration</source>
        <translation>ゲスト統合</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="763"/>
        <source>CUBE device</source>
        <translation>CUBE デバイス</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="764"/>
        <source>How the guest tools talk to VirtualCUBE.</source>
        <translation>ゲストツールが VirtualCUBE と通信するためのデバイスです。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="774"/>
        <source>Share the clipboard</source>
        <translation>クリップボードを共有</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="780"/>
        <source>Fit the guest&apos;s screen to the window</source>
        <translation>ゲストの画面サイズをウィンドウに合わせる</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="786"/>
        <source>Keep the guest&apos;s clock right</source>
        <translation>ゲストの時計を合わせる</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="792"/>
        <source>Attach the Guest Tools CD</source>
        <translation>ゲストツール CD を接続</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="798"/>
        <source>Shared memory</source>
        <translation>共有メモリー</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="799"/>
        <source>More for captured screens of passed-through GPUs at high resolutions.</source>
        <translation>パススルーした GPU の画面を高解像度でキャプチャーするなら多めに。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="810"/>
        <source>VR</source>
        <translation>VR</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="814"/>
        <source>Pass VR headsets through</source>
        <translation>VR ヘッドセットをパススルー</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="815"/>
        <source>Headsets and controllers plugged into the host go to the guest&apos;s own VR runtime. Pass the headset&apos;s GPU through too.</source>
        <translation>ホストに接続したヘッドセットとコントローラーを、ゲストの VR ランタイムに渡します。ヘッドセットをつないだ GPU もパススルーしてください。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="820"/>
        <source>Show the screen in the host&apos;s headset</source>
        <translation>ホストのヘッドセットに画面を表示</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="821"/>
        <source>Through %1.</source>
        <translation>%1 を使います。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="821"/>
        <source>Needs an OpenXR runtime (Monado, SteamVR, WiVRn…).</source>
        <translation>OpenXR ランタイム (Monado、SteamVR、WiVRn など) が必要です。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="829"/>
        <source>Advanced</source>
        <translation>詳細</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="833"/>
        <source>QEMU</source>
        <translation>QEMU</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="834"/>
        <source>Automatic picks, for each start, the QEMU on this host that gives the machine the most.</source>
        <translation>「自動」では、起動のたびに、このホストでマシンに最も多くの機能を提供できる QEMU を選びます。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="844"/>
        <source>Extra QEMU arguments</source>
        <translation>QEMU の追加引数</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="852"/>
        <source>Show the QEMU command line</source>
        <translation>QEMU のコマンドラインを表示</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="861"/>
        <source>Folder</source>
        <translation>フォルダー</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="882"/>
        <source>Changes apply at the machine&apos;s next start.</source>
        <translation>変更はマシンの次回起動から反映されます。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="882"/>
        <source>Unsaved changes</source>
        <translation>未保存の変更があります</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="886"/>
        <source>Revert</source>
        <translation>元に戻す</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="891"/>
        <source>Apply</source>
        <translation>適用</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="903"/>
        <source>Choose an ISO</source>
        <translation>ISO を選択</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="904"/>
        <source>Disc images (*.iso *.img)</source>
        <translation>ディスクイメージ (*.iso *.img)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="904"/>
        <location filename="../qml/SettingsView.qml" line="956"/>
        <source>All files (*)</source>
        <translation>すべてのファイル (*)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="910"/>
        <source>Add a disk</source>
        <translation>ディスクを追加</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="915"/>
        <source>Size</source>
        <translation>サイズ</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="929"/>
        <source>The image grows as the guest writes to it.</source>
        <translation>イメージはゲストが書き込むにつれて大きくなります。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="935"/>
        <source>Use an existing image…</source>
        <translation>既存のイメージを使う…</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="943"/>
        <source>Add</source>
        <translation>追加</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="955"/>
        <source>Choose a disk image</source>
        <translation>ディスクイメージを選択</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="956"/>
        <source>Disk images (*.qcow2 *.img *.raw)</source>
        <translation>ディスクイメージ (*.qcow2 *.img *.raw)</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="964"/>
        <source>Grow disk %1</source>
        <translation>ディスク %1 を拡張</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="965"/>
        <source>Then grow the partition in the guest to use the space. A disk cannot shrink.</source>
        <translation>空き容量を使うには、ゲスト内でパーティションも拡張してください。ディスクは縮小できません。</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="980"/>
        <source>Grow</source>
        <translation>拡張</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="992"/>
        <source>Remove disk %1?</source>
        <translation>ディスク %1 を取り外しますか?</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="996"/>
        <source>Delete its image too</source>
        <translation>イメージファイルも削除する</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="1012"/>
        <source>QEMU command line</source>
        <translation>QEMU のコマンドライン</translation>
    </message>
    <message>
        <location filename="../qml/SettingsView.qml" line="1022"/>
        <source>Copy</source>
        <translation>コピー</translation>
    </message>
</context>
<context>
    <name>SnapshotsView</name>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="49"/>
        <source>Snapshots are taken and restored while the machine is off.</source>
        <translation>スナップショットの作成と復元は、マシンの電源がオフのときに行えます。</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="53"/>
        <source>Take a snapshot</source>
        <translation>スナップショットを作成</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="58"/>
        <source>Name</source>
        <translation>名前</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="64"/>
        <source>Take snapshot</source>
        <translation>スナップショットを作成</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="74"/>
        <source>Snapshots</source>
        <translation>スナップショット</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="79"/>
        <source>No snapshots yet.</source>
        <translation>スナップショットはまだありません。</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="80"/>
        <source>A snapshot keeps the disks as they are, to come back to later (before an update, say).</source>
        <translation>スナップショットはディスクの現在の状態を保存し、あとで (アップデートの前など) その状態に戻せるようにします。</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="92"/>
        <source>Restore…</source>
        <translation>復元…</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="102"/>
        <source>Delete</source>
        <translation>削除</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="116"/>
        <source>Restore %1?</source>
        <translation>%1 に復元しますか?</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="117"/>
        <source>The disks go back to how they were then. What changed since is lost.</source>
        <translation>ディスクはその時点の状態に戻ります。それ以降の変更は失われます。</translation>
    </message>
    <message>
        <location filename="../qml/SnapshotsView.qml" line="120"/>
        <source>Restore</source>
        <translation>復元</translation>
    </message>
</context>
<context>
    <name>Util</name>
    <message>
        <location filename="../qml/Util.js" line="32"/>
        <source>Running</source>
        <translation>実行中</translation>
    </message>
    <message>
        <location filename="../qml/Util.js" line="33"/>
        <source>Paused</source>
        <translation>一時停止中</translation>
    </message>
    <message>
        <location filename="../qml/Util.js" line="34"/>
        <source>Starting…</source>
        <translation>起動しています…</translation>
    </message>
    <message>
        <location filename="../qml/Util.js" line="35"/>
        <source>Shutting down…</source>
        <translation>シャットダウン中…</translation>
    </message>
    <message>
        <location filename="../qml/Util.js" line="36"/>
        <source>Off</source>
        <translation>オフ</translation>
    </message>
    <message>
        <location filename="../qml/Util.js" line="42"/>
        <source>Windows</source>
        <translation>Windows</translation>
    </message>
    <message>
        <location filename="../qml/Util.js" line="43"/>
        <source>Linux</source>
        <translation>Linux</translation>
    </message>
    <message>
        <location filename="../qml/Util.js" line="44"/>
        <source>Other</source>
        <translation>その他</translation>
    </message>
    <message>
        <location filename="../qml/Util.js" line="63"/>
        <source>%1 d %2:%3</source>
        <translation>%1日 %2:%3</translation>
    </message>
</context>
<context>
    <name>main</name>
    <message>
        <location filename="../src/main.cpp" line="72"/>
        <source>Run and manage virtual machines.</source>
        <translation>仮想マシンを実行・管理します。</translation>
    </message>
    <message>
        <location filename="../src/main.cpp" line="76"/>
        <source>Open the machine NAME (its name or ID).</source>
        <translation>マシン NAME (名前または ID) を開きます。</translation>
    </message>
    <message>
        <location filename="../src/main.cpp" line="78"/>
        <source>Open a window even if one is open.</source>
        <translation>すでにウィンドウが開いていても新しいウィンドウを開きます。</translation>
    </message>
</context>
</TS>
