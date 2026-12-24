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
        "Show Full Message" => ["顯示完整訊息", "显示完整消息", "全文を表示"],
        "Show Less" => ["收合", "收起", "折りたたむ"],
        "Needs an ACP Adapter" => [
            "需要 ACP 轉接器",
            "需要 ACP 适配器",
            "ACP アダプターが必要",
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
        "Sending…" => ["傳送中…", "发送中…", "送信中…"],
        "Working…" => ["工作中…", "工作中…", "作業中…"],
        "Stopping…" => ["停止中…", "正在停止…", "停止しています…"],
        "Starting Agent…" => ["正在啟動 Agent…", "正在启动 Agent…", "Agent を起動中…"],
        "Waiting for your approval" => ["等待你的核准", "等待你的批准", "承認を待っています"],
        "Worked for {duration}" => [
            "工作了 {duration}",
            "工作了 {duration}",
            "{duration} 作業しました",
        ],
        "Show work" => ["顯示過程", "显示过程", "作業内容を表示"],
        "Jump to Latest Message" => ["跳到最新訊息", "跳到最新消息", "最新のメッセージへ移動"],
        "Send Message" => ["傳送訊息", "发送消息", "メッセージを送信"],
        "Queue Message" => ["將訊息排隊", "将消息排队", "メッセージを待機に追加"],
        "Stop Agent" => ["停止 Agent", "停止 Agent", "Agent を停止"],
        "Resume" => ["繼續", "继续", "再開"],
        "Edit Queued Message" => ["編輯排隊訊息", "编辑排队消息", "待機中のメッセージを編集"],
        "Delete Queued Message" => ["刪除排隊訊息", "删除排队消息", "待機中のメッセージを削除"],
        "{count} queued, sent when this turn ends" => [
            "已排隊 {count} 則，這一輪結束後送出",
            "已排队 {count} 条，这一轮结束后发送",
            "{count} 件待機中、このターンの終了後に送信",
        ],
        "Queued messages are paused because the last turn did not finish normally." => [
            "上一輪沒有正常結束，排隊的訊息已暫停。",
            "上一轮没有正常结束，排队的消息已暂停。",
            "前のターンが正常に終了しなかったため、待機中のメッセージを一時停止しました。",
        ],
        "The queue is full. Wait for a turn to end or delete a queued message." => [
            "排隊已滿。請等這一輪結束，或刪除一則排隊訊息。",
            "排队已满。请等这一轮结束，或删除一条排队消息。",
            "キューがいっぱいです。ターンの終了を待つか、待機中のメッセージを削除してください。",
        ],
        "Message {agent}…" => [
            "傳訊息給 {agent}…",
            "发消息给 {agent}…",
            "{agent} にメッセージ…",
        ],
        "{count} failed" => ["{count} 個失敗", "{count} 个失败", "{count} 件失敗"],
        "Read {count} file" | "Read {count} files" => [
            "讀取 {count} 個檔案",
            "读取 {count} 个文件",
            "{count} 件のファイルを読み取り",
        ],
        "{title} (Fork)" => ["{title}（分支）", "{title}（分支）", "{title}（分岐）"],
        "Changed {count} file" | "Changed {count} files" => [
            "修改 {count} 個檔案",
            "修改 {count} 个文件",
            "{count} 件のファイルを変更",
        ],
        "Searched {count} time" | "Searched {count} times" => {
            ["搜尋 {count} 次", "搜索 {count} 次", "{count} 回検索"]
        }
        "Ran {count} command" | "Ran {count} commands" => [
            "執行 {count} 個指令",
            "执行 {count} 个命令",
            "{count} 件のコマンドを実行",
        ],
        "Opened {count} web page" | "Opened {count} web pages" => [
            "開啟 {count} 個網頁",
            "打开 {count} 个网页",
            "{count} 件のページを表示",
        ],
        "Used {count} tool" | "Used {count} tools" => [
            "使用 {count} 個工具",
            "使用 {count} 个工具",
            "{count} 件のツールを使用",
        ],
        "Reading…" => ["讀取中…", "读取中…", "読み取り中…"],
        "Changing files…" => ["修改檔案中…", "修改文件中…", "ファイルを変更中…"],
        "Searching…" => ["搜尋中…", "搜索中…", "検索中…"],
        "Running a command…" => ["執行指令中…", "执行命令中…", "コマンドを実行中…"],
        "Opening a web page…" => ["開啟網頁中…", "打开网页中…", "ページを表示中…"],
        "Using a tool…" => ["使用工具中…", "使用工具中…", "ツールを使用中…"],
        "Thinking" => ["思考中", "思考中", "思考中"],
        "Thought" => ["思考過程", "思考过程", "思考内容"],
        "Input" => ["輸入", "输入", "入力"],
        "Output" => ["輸出", "输出", "出力"],
        "Loading details…" => ["載入詳細內容中…", "正在加载详细内容…", "詳細を読み込み中…"],
        "The details could not be loaded." => ["無法載入詳細內容。", "无法加载详细内容。", "詳細を読み込めませんでした。"],
        "The Agent reported no details." => ["Agent 沒有回報詳細內容。", "Agent 没有报告详细内容。", "Agent から詳細の報告はありません。"],
        "Only a part of the details is shown." => ["只顯示部分詳細內容。", "仅显示部分详细内容。", "詳細の一部だけを表示しています。"],
        "Tasks {progress}" => ["任務 {progress}", "任务 {progress}", "タスク {progress}"],
        "Context {percent}% used, {used} of {size} tokens" => ["上下文已使用 {percent}%，{used} / {size} tokens", "上下文已使用 {percent}%，{used} / {size} tokens", "コンテキスト使用率 {percent}%、{used} / {size} トークン"],
        "Cost {amount}" => ["費用 {amount}", "费用 {amount}", "費用 {amount}"],
        "Attach Files" => ["附加檔案", "附加文件", "ファイルを添付"],
        "Remove Attachment" => ["移除附件", "移除附件", "添付を削除"],
        "Attaching {name}…" => ["正在附加 {name}…", "正在附加 {name}…", "{name} を添付中…"],
        "Pasted Picture" => ["貼上的圖片", "粘贴的图片", "貼り付けた画像"],
        "This Agent does not take pictures, so it gets a link to the file." => ["這個 Agent 不接受圖片，所以會收到檔案連結。", "这个 Agent 不接受图片，所以会收到文件链接。", "この Agent は画像を受け取れないため、ファイルへのリンクを送ります。"],
        "A message can carry up to 10 files." => ["一則訊息最多可附加 10 個檔案。", "一条消息最多可附加 10 个文件。", "1 件のメッセージに添付できるファイルは 10 個までです。"],
        "The picture could not be attached." => ["無法附加這張圖片。", "无法附加这张图片。", "画像を添付できませんでした。"],
        "Send Now" => ["立即傳送", "立即发送", "今すぐ送信"],
        "Find in Chat" => ["在聊天中尋找", "在聊天中查找", "チャット内を検索"],
        "No matches" => ["沒有相符項目", "没有匹配项", "一致なし"],
        "{current} of {count}" => ["{current} / {count}", "{current} / {count}", "{current} / {count}"],
        "Loading earlier messages…" => ["載入較早的訊息中…", "正在加载较早的消息…", "以前のメッセージを読み込み中…"],
        "Previous Match" => ["上一個相符項目", "上一个匹配项", "前の一致"],
        "Next Match" => ["下一個相符項目", "下一个匹配项", "次の一致"],
        "Quote" => ["引用", "引用", "引用"],
        "Edit Message" => ["編輯訊息", "编辑消息", "メッセージを編集"],
        "Fork From Here" => ["從這裡分支", "从这里分支", "ここから分岐"],
        "Fork Chat" => ["分支聊天", "分支聊天", "チャットを分岐"],
        "Available when the Agent is done" => ["Agent 完成後可用", "Agent 完成后可用", "Agent の完了後に使えます"],
        "The chat is busy. Try again in a moment." => ["聊天忙碌中，請稍後再試。", "聊天正忙，请稍后再试。", "チャットが処理中です。少し待ってからお試しください。"],
        "This removes this message and everything after it from the chat. Files that were changed stay as they are." => ["這會從聊天中移除這則訊息和之後的所有內容。已變更的檔案會維持現狀。", "这会从聊天中移除这条消息和之后的所有内容。已更改的文件会保持现状。", "このメッセージとそれ以降の内容をチャットから削除します。変更済みのファイルはそのまま残ります。"],
        _ => return management_tr(locale, source),
    };
    translations[index].to_owned()
}

pub(super) fn chat_template(locale: UiLocale, source: &str, name: &str, value: &str) -> String {
    chat_text(locale, source).replace(&format!("{{{name}}}"), value)
}
