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
        _ => return management_tr(locale, source),
    };
    translations[index].to_owned()
}

pub(super) fn chat_template(locale: UiLocale, source: &str, name: &str, value: &str) -> String {
    chat_text(locale, source).replace(&format!("{{{name}}}"), value)
}
