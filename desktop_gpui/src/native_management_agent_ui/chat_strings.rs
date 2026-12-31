//! Words of the chat transcript and composer that only this client shows.
use super::*;

pub(super) fn chat_text(locale: UiLocale, source: &str) -> String {
    let index = match locale {
        UiLocale::English => return source.to_owned(),
        UiLocale::TraditionalChinese => 0,
        UiLocale::SimplifiedChinese => 1,
        UiLocale::Japanese => 2,
    };
    let translations = match source {
        "Needs an ACP Adapter" => [
            "需要 ACP 轉接器",
            "需要 ACP 适配器",
            "ACP アダプターが必要",
        ],
        "Not Ready" => ["尚未就緒", "尚未就绪", "準備ができていません"],
        "Click to copy the update command." => [
            "點一下複製更新指令。",
            "点击复制更新命令。",
            "クリックで更新コマンドをコピーします。",
        ],
        "Click to copy the install command." => [
            "點一下複製安裝指令。",
            "点击复制安装命令。",
            "クリックでインストールコマンドをコピーします。",
        ],
        "Copied. Run it in a terminal, then open this list again." => [
            "已複製。請在終端機執行，再重新開啟這個選單。",
            "已复制。请在终端运行，再重新打开此菜单。",
            "コピーしました。ターミナルで実行し、この一覧を開き直してください。",
        ],
        "Copy Message" => ["複製訊息", "复制消息", "メッセージをコピー"],
        "Jump to Latest Message" => ["跳到最新訊息", "跳到最新消息", "最新のメッセージへ移動"],
        "Send Message" => ["傳送訊息", "发送消息", "メッセージを送信"],
        "Stop Agent" => ["停止 Agent", "停止 Agent", "Agent を停止"],
        "Edited {count} file" | "Edited {count} files" => [
            "編輯 {count} 個檔案",
            "编辑 {count} 个文件",
            "{count} 件のファイルを編集",
        ],
        "Details" => ["詳細資料", "详细信息", "詳細"],
        "Thinking" => ["思考中", "思考中", "思考中"],
        "The details could not be loaded." => ["無法載入詳細內容。", "无法加载详细内容。", "詳細を読み込めませんでした。"],
        "The Agent reported no details." => ["Agent 沒有回報詳細內容。", "Agent 没有报告详细内容。", "Agent から詳細の報告はありません。"],
        "Only a part of the details is shown." => ["只顯示部分詳細內容。", "仅显示部分详细内容。", "詳細の一部だけを表示しています。"],
        "Tasks {progress}" => ["任務 {progress}", "任务 {progress}", "タスク {progress}"],
        "Cost {amount}" => ["費用 {amount}", "费用 {amount}", "費用 {amount}"],
        "Attaching {name}…" => ["正在附加 {name}…", "正在附加 {name}…", "{name} を添付中…"],
        "Pasted Picture" => ["貼上的圖片", "粘贴的图片", "貼り付けた画像"],
        "This Agent does not take pictures, so it gets a link to the file." => ["這個 Agent 不接受圖片，所以會收到檔案連結。", "这个 Agent 不接受图片，所以会收到文件链接。", "この Agent は画像を受け取れないため、ファイルへのリンクを送ります。"],
        "A message can carry up to 10 files." => ["一則訊息最多可附加 10 個檔案。", "一条消息最多可附加 10 个文件。", "1 件のメッセージに添付できるファイルは 10 個までです。"],
        "Drawing diagram..." => ["正在繪製圖表...", "正在绘制图表...", "図を描画中..."],
        "Diagram" => ["圖表", "图表", "図"],
        "Open Diagram" => ["開啟圖表", "打开图表", "図を開く"],
        "This diagram is too large to draw." => [
            "這張圖太大，無法繪製。",
            "这张图太大，无法绘制。",
            "この図は大きすぎて描画できません。",
        ],
        "This diagram could not be drawn." => [
            "無法繪製這張圖。",
            "无法绘制这张图。",
            "この図を描画できませんでした。",
        ],
        "Previous Picture" => ["上一張圖片", "上一张图片", "前の画像"],
        "Next Picture" => ["下一張圖片", "下一张图片", "次の画像"],
        "The picture could not be attached." => ["無法附加這張圖片。", "无法附加这张图片。", "画像を添付できませんでした。"],
        "Send Now" => ["立即傳送", "立即发送", "今すぐ送信"],
        "{current} of {count}" => ["{current} / {count}", "{current} / {count}", "{current} / {count}"],
        "Edit Message" => ["編輯訊息", "编辑消息", "メッセージを編集"],
        "Fork From Here" => ["從這裡分支", "从这里分支", "ここから分岐"],
        "Fork Chat" => ["分支聊天", "分支聊天", "チャットを分岐"],
        "Available when the Agent is done" => ["Agent 完成後可用", "Agent 完成后可用", "Agent の完了後に使えます"],
        "The chat is busy. Try again in a moment." => ["聊天忙碌中，請稍後再試。", "聊天正忙，请稍后再试。", "チャットが処理中です。少し待ってからお試しください。"],
        "This removes this message and everything after it from the chat. Files that were changed stay as they are." => ["這會從聊天中移除這則訊息和之後的所有內容。已變更的檔案會維持現狀。", "这会从聊天中移除这条消息和之后的所有内容。已更改的文件会保持现状。", "このメッセージとそれ以降の内容をチャットから削除します。変更済みのファイルはそのまま残ります。"],
        "Bot" => ["機器人", "机器人", "ボット"],
        "From (YYYY-MM-DD)" => ["開始日期 (YYYY-MM-DD)", "开始日期 (YYYY-MM-DD)", "開始日 (YYYY-MM-DD)"],
        "Until (YYYY-MM-DD)" => ["結束日期 (YYYY-MM-DD)", "结束日期 (YYYY-MM-DD)", "終了日 (YYYY-MM-DD)"],
        "Raw result reported; content not retained." => ["已回報原始結果，但未保留內容。", "已报告原始结果，但未保留内容。", "元の結果は報告されましたが、内容は保存されていません。"],
        "Raw input and output are not retained in chat history." => ["對話紀錄不保留原始輸入與輸出。", "对话记录不保留原始输入与输出。", "元の入力と出力はチャット履歴に保存されません。"],
        _ => return management_tr(locale, source),
    };
    translations[index].to_owned()
}

pub(super) fn chat_template(locale: UiLocale, source: &str, name: &str, value: &str) -> String {
    chat_text(locale, source).replace(&format!("{{{name}}}"), value)
}
