use super::*;
pub(in crate::native_management_agent_ui) fn bot_text(locale: UiLocale, source: &str) -> String {
    let index = match locale {
        UiLocale::English => return source.to_owned(),
        UiLocale::TraditionalChinese => 0,
        UiLocale::SimplifiedChinese => 1,
        UiLocale::Japanese => 2,
    };
    let translations = match source {
        "Bots" => ["機器人", "机器人", "ボット"],
        "New Bot" => ["新增機器人", "新建机器人", "ボットを追加"],
        "Bot Name" => ["機器人名稱", "机器人名称", "ボット名"],
        "Purpose (Local Notes)" => [
            "用途（本機備註）",
            "用途（本机备注）",
            "目的（ローカルメモ）",
        ],
        "Refresh Bots" => ["重新整理機器人", "刷新机器人", "ボットを更新"],
        "Edit" => ["編輯", "编辑", "編集"],
        "Archive Bot" => ["封存機器人", "归档机器人", "ボットをアーカイブ"],
        "Restore Bot" => ["還原機器人", "恢复机器人", "ボットを復元"],
        "Show Archived" => ["顯示已封存", "显示已归档", "アーカイブ済みを表示"],
        "Hide Archived" => ["隱藏已封存", "隐藏已归档", "アーカイブ済みを隠す"],
        "Archived" => ["已封存", "已归档", "アーカイブ済み"],
        "Import Classic Bots" => [
            "匯入 Classic 機器人",
            "导入 Classic 机器人",
            "Classic のボットを取り込む",
        ],
        "Link Existing Session" => [
            "連結既有工作階段",
            "关联现有会话",
            "既存セッションを関連付ける",
        ],
        "New Session" => ["新增工作階段", "新建会话", "セッションを追加"],
        "Create Stopped Session" => [
            "建立未啟動的工作階段",
            "创建未启动的会话",
            "停止中のセッションを作成",
        ],
        "Session Not Verified" => ["工作階段未驗證", "会话未验证", "セッション未確認"],
        "Unverified Host session" => [
            "未驗證的 Host 對話",
            "未验证的 Host 对话",
            "未確認の Host セッション",
        ],
        "Unverified links are not opened. Refresh to check the Host." => [
            "未驗證的連結不會開啟，請重新整理以檢查 Host。",
            "未验证的关联不会打开，请刷新以检查 Host。",
            "未確認リンクは開けません。更新して Host を確認してください。",
        ],
        "Remove Unverified Link" => [
            "移除未驗證連結",
            "移除未验证关联",
            "未確認リンクを削除",
        ],
        "Choose Worktree" => ["選擇工作樹", "选择工作树", "ワークツリーを選択"],
        "Go to Worktree" => ["前往工作樹", "转到工作树", "ワークツリーへ移動"],
        "Clear Worktree" => [
            "清除工作樹捷徑",
            "清除工作树快捷方式",
            "ワークツリーのリンクを解除",
        ],
        "Unlink" => ["解除連結", "取消关联", "関連付けを解除"],
        "Close Picker" => ["關閉選單", "关闭选单", "選択を閉じる"],
        "No active Bots." => [
            "沒有未封存的機器人。",
            "没有未归档的机器人。",
            "アクティブなボットがありません。",
        ],
        "A worktree bookmark only changes the view." => [
            "工作樹捷徑只切換畫面。",
            "工作树快捷方式只切换界面。",
            "ワークツリーへのリンクは表示のみを切り替えます。",
        ],
        "A running Runtime Host is required." => [
            "需要運行中的 Runtime Host。",
            "需要运行中的 Runtime Host。",
            "実行中の Runtime Host が必要です。",
        ],
        "Cannot read local Bot profiles." => [
            "無法讀取本機機器人設定。",
            "无法读取本机机器人设置。",
            "ローカルのボット設定を読み込めません。",
        ],
        "Host sessions could not be verified." => [
            "無法驗證 Host 工作階段。",
            "无法验证 Host 会话。",
            "Host のセッションを確認できませんでした。",
        ],
        "Host worktrees could not be verified." => [
            "無法驗證 Host 工作樹。",
            "无法验证 Host 工作树。",
            "Host のワークツリーを確認できませんでした。",
        ],
        "Host providers could not be verified." => [
            "無法驗證 Host 提供者。",
            "无法验证 Host 提供方。",
            "Host のプロバイダーを確認できませんでした。",
        ],
        "Bot changes could not be saved." => [
            "無法儲存機器人變更。",
            "无法保存机器人修改。",
            "ボットの変更を保存できませんでした。",
        ],
        "Session creation was not confirmed. Retry the same request." => [
            "尚未確認已建立工作階段。請重試同一個請求。",
            "尚未确认创建会话。请重试同一请求。",
            "セッションの作成を確認できません。同じ要求を再試行してください。",
        ],
        "This worktree is no longer available." => [
            "這個工作樹已無法使用。",
            "此工作树已不可用。",
            "このワークツリーは利用できなくなりました。",
        ],
        "Choose a Bot to see its sessions." => [
            "選擇機器人以查看工作階段。",
            "选择机器人以查看会话。",
            "ボットを選択してセッションを表示します。",
        ],
        "Bot Details" => ["機器人詳細資料", "机器人详细信息", "ボットの詳細"],
        "Home Chat" => ["主對話", "主会话", "ホームチャット"],
        "Set Home Chat" => ["設為主對話", "设为主会话", "ホームチャットに設定"],
        "Clear Home Chat" => ["取消主對話", "取消主会话", "ホームチャットを解除"],
        "Home Chat unavailable" => [
            "主對話無法使用",
            "主会话无法使用",
            "ホームチャットを利用できません",
        ],
        "No Home Chat" => ["尚未設定主對話", "还未设置主会话", "ホームチャット未設定"],
        _ => return tr(locale, source),
    };
    translations[index].to_owned()
}
