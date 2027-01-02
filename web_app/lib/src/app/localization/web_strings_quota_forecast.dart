/// English sources with their zh-TW, zh-CN and ja translations: how long a
/// quota lasts.
const quotaForecastStrings = <String, List<String>>{
  'At this pace it runs out around {date}, {span} before the reset': [
    '照目前速度，約 {date} 用完，比重置早 {span}',
    '按目前速度，约 {date} 用完，比重置早 {span}',
    '現在のペースでは {date} 頃に使い切り、リセットより {span} 早くなります',
  ],
  'At this pace it runs out around {date}': [
    '照目前速度，約 {date} 用完',
    '按目前速度，约 {date} 用完',
    '現在のペースでは {date} 頃に使い切ります',
  ],
  'Enough until the reset, with about {percent}% left': [
    '重置前夠用，預計還剩約 {percent}%',
    '重置前够用，预计还剩约 {percent}%',
    'リセットまで足り、約 {percent}% 残る見込みです',
  ],
  'Enough at this pace': ['照目前速度夠用', '按目前速度够用', '現在のペースなら足ります'],
  'This quota is used up': ['額度已用完', '额度已用完', '割り当てを使い切りました'],
  'Estimated from {count} previous periods': [
    '依前 {count} 個週期估計',
    '根据前 {count} 个周期估计',
    '過去 {count} 回分の使用ペースから推定',
  ],
  'Not enough data to estimate yet': [
    '資料還不夠，無法推估',
    '数据还不够，无法推估',
    'データが足りないため、まだ推定できません',
  ],
  '1 day': ['1 天', '1 天', '1 日'],
  '{count} days': ['{count} 天', '{count} 天', '{count} 日'],
  '1 hour': ['1 小時', '1 小时', '1 時間'],
  '{count} hours': ['{count} 小時', '{count} 小时', '{count} 時間'],
  '1 minute': ['1 分鐘', '1 分钟', '1 分'],
  '{count} minutes': ['{count} 分鐘', '{count} 分钟', '{count} 分'],
  'Estimate': ['推估', '推估', '推定'],
  'On an even pace': ['與平均進度相同', '与平均进度相同', '平均ペースどおりです'],
  '{percent}% ahead of an even pace': [
    '比平均進度快 {percent}%',
    '比平均进度快 {percent}%',
    '平均ペースより {percent}% 速いです',
  ],
  '{percent}% behind an even pace': [
    '比平均進度慢 {percent}%',
    '比平均进度慢 {percent}%',
    '平均ペースより {percent}% 遅いです',
  ],
  'Five-hour periods until the reset: {count}': [
    '到重置前還有幾個五小時：{count}',
    '到重置前还有几个五小时：{count}',
    'リセットまでの 5 時間枠：{count}',
  ],
  'Use about {percent}% of each five-hour period': [
    '建議每個五小時用約 {percent}%',
    '建议每个五小时用约 {percent}%',
    '5 時間枠ごとに約 {percent}% の利用が目安です',
  ],
  'Unknown model': ['未知模型', '未知模型', '不明なモデル'],
  '{name}: one piece of work takes about {percent}% of the week': [
    '{name}：一般工作一件約用本週的 {percent}%',
    '{name}：一般工作一件约用本周的 {percent}%',
    '{name}：通常の作業 1 件で週の約 {percent}% を使います',
  ],
  '{name}: about {count} more fit now': [
    '{name}：現在約還能做 {count} 件',
    '{name}：现在约还能做 {count} 件',
    '{name}：今はあと約 {count} 件できます',
  ],
  '{name}: about {count} more fit until the reset': [
    '{name}：到重置前約還能做 {count} 件',
    '{name}：到重置前约还能做 {count} 件',
    '{name}：リセットまであと約 {count} 件できます',
  ],
  'Not enough finished work to tell what one piece takes': [
    '完成的工作還不夠，無法推估一件用多少',
    '完成的工作还不够，无法推估一件用多少',
    '完了した作業が足りず、1 件あたりの使用量はまだ分かりません',
  ],
  'Resets {date}': ['{date} 重置', '{date} 重置', '{date} にリセット'],
  'Remaining': ['剩餘', '剩余', '残り'],
  'Even Use': ['平均用完', '平均用完', '均等利用'],
  'Now': ['現在', '现在', '現在'],
  'Reading history…': ['正在讀取紀錄…', '正在读取记录…', '履歴を読み込んでいます…'],
  'No history yet': ['還沒有紀錄', '还没有记录', '履歴はまだありません'],
  'Runs Out First': ['最先用完', '最先用完', '最初に使い切り'],
  'At this pace it is about to run out': [
    '照目前速度，即將用完',
    '按目前速度，即将用完',
    '現在のペースではまもなく使い切ります',
  ],
  'Still gathering records': ['還在累積紀錄', '还在积累记录', '記録を蓄積しています'],
  'Recent {count} estimates were off by {percent}% on average': [
    '最近 {count} 次推估平均差 {percent}%',
    '最近 {count} 次推估平均差 {percent}%',
    '直近 {count} 回の推定は平均 {percent}% ずれていました',
  ],
  'Estimates were adjusted on {date}': [
    '{date} 調整過推估',
    '{date} 调整过推估',
    '{date} に推定を調整しました',
  ],
  'Estimates went back to the defaults on {date}': [
    '{date} 推估已改回預設',
    '{date} 推估已改回默认',
    '{date} に推定が既定値に戻りました',
  ],
  'Defaults were restored on {date}': [
    '{date} 已還原成預設',
    '{date} 已还原为默认',
    '{date} に既定値へ戻しました',
  ],
};
