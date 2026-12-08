param([long]$Handle,[string]$Kind)
$ErrorActionPreference='Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
function Emit($record) { $record | ConvertTo-Json -Compress -Depth 6 }
function DescribeRect($rects) {
    @($rects | ForEach-Object { @{'x'=$_.X;'y'=$_.Y;'w'=$_.Width;'h'=$_.Height} })
}
function Attempt($label,[scriptblock]$action) {
    try { Emit @{event='attempt';method=$label;result=(&$action)} }
    catch { Emit @{event='attempt_error';method=$label;error=$_.Exception.Message} }
}
function TextProbe($element,$path) {
    $pattern=$null
    if(!$element.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern,[ref]$pattern)){return}
    try {
        $doc=$pattern.DocumentRange
        $needle='AleraNavigationTarget03'
        $text=$doc.GetText(65536)
        $offset=$text.IndexOf($needle,[StringComparison]::Ordinal)
        Emit @{event='document_range';path=$path;chars=$text.Length;offset=$offset;selection=[string]$pattern.SupportedTextSelection}
        if($offset -lt 0){return}
        # Word's preview handler advertises FindText, but throws
        # E_UNEXPECTED and can invalidate the document provider. Do not use it.
        # Reconstruct the exact range using verified character endpoints.
        $target=$doc.Clone()
        $target.MoveEndpointByRange([System.Windows.Automation.Text.TextPatternRangeEndpoint]::End,
            $doc,[System.Windows.Automation.Text.TextPatternRangeEndpoint]::Start)
        $moved=$target.MoveEndpointByUnit([System.Windows.Automation.Text.TextPatternRangeEndpoint]::End,
            [System.Windows.Automation.Text.TextUnit]::Character,$offset)
        $target.MoveEndpointByRange([System.Windows.Automation.Text.TextPatternRangeEndpoint]::Start,
            $target,[System.Windows.Automation.Text.TextPatternRangeEndpoint]::End)
        $length=$target.MoveEndpointByUnit([System.Windows.Automation.Text.TextPatternRangeEndpoint]::End,
            [System.Windows.Automation.Text.TextUnit]::Character,$needle.Length)
        $actual=$target.GetText(128)
        Emit @{event='range_move';path=$path;offset=$offset;moved=$moved;length=$length;matched=$actual;exact=($actual -ceq $needle)}
        if($actual -cne $needle){return}
        $before=@(DescribeRect ($target.GetBoundingRectangles()))
        $target.ScrollIntoView($true)
        Start-Sleep -Milliseconds 250
        $after=@(DescribeRect ($target.GetBoundingRectangles()))
        $selected=$false
        $selectionError=$null
        try {
            if($pattern.SupportedTextSelection -ne [System.Windows.Automation.SupportedTextSelection]::None) {
                $target.Select()
                $selected=@($pattern.GetSelection() | ForEach-Object {$_.GetText(128)}) -contains 'AleraNavigationTarget03'
            }
        } catch {$selectionError=$_.Exception.Message}
        Emit @{event='text';path=$path;found=$true;before=$before;after=$after;selected=$selected;selection=[string]$pattern.SupportedTextSelection;selection_error=$selectionError}
    } catch { Emit @{event='text_error';path=$path;error=$_.Exception.Message} }
}
function ScrollProbe($element,$path) {
    $pattern=$null
    if(!$element.TryGetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern,[ref]$pattern)){return}
    try {
        $p=$pattern.Current
        Emit @{event='scroll';path=$path;vertical=$p.VerticallyScrollable;horizontal=$p.HorizontallyScrollable;v_percent=$p.VerticalScrollPercent;v_size=$p.VerticalViewSize}
        if($p.VerticallyScrollable) {
            $before=$p.VerticalScrollPercent
            $pattern.SetScrollPercent(-1,50)
            Start-Sleep -Milliseconds 250
            $after=$pattern.Current.VerticalScrollPercent
            Emit @{event='scroll_test';path=$path;before=$before;after=$after}
            if($before -ge 0){$pattern.SetScrollPercent(-1,$before)}
        }
    } catch {Emit @{event='scroll_error';path=$path;error=$_.Exception.Message}}
}
function GridProbe($element,$path) {
    $pattern=$null
    if(!$element.TryGetCurrentPattern([System.Windows.Automation.GridPattern]::Pattern,[ref]$pattern)){return}
    try {
        $rows=$pattern.Current.RowCount
        $cols=$pattern.Current.ColumnCount
        Emit @{event='grid';path=$path;rows=$rows;cols=$cols}
        if($Kind -ne 'xlsx' -or $rows -lt 200 -or $cols -lt 2){return}
        $cell=$pattern.GetItem(199,1)
        $before=DescribeRect @($cell.Current.BoundingRectangle)
        $valuePattern=$null
        $value=$null
        if($cell.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$valuePattern)){$value=$valuePattern.Current.Value}
        $scroll=$null
        $canScroll=$cell.TryGetCurrentPattern([System.Windows.Automation.ScrollItemPattern]::Pattern,[ref]$scroll)
        if($canScroll){$scroll.ScrollIntoView();Start-Sleep -Milliseconds 220}
        $after=DescribeRect @($cell.Current.BoundingRectangle)
        $select=$null
        $selected=$false
        if(($value -eq 'AleraNavigationTarget03' -or $cell.Current.Name -eq 'AleraNavigationTarget03') -and $cell.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern,[ref]$select)){
            $select.Select()
            $selected=$select.Current.IsSelected
        }
        Emit @{event='cell';path=$path;name=$cell.Current.Name;value=$value;before=$before;after=$after;scroll_item=$canScroll;selected=$selected;offscreen=$cell.Current.IsOffscreen}
    } catch {Emit @{event='grid_error';path=$path;error=$_.Exception.Message}}
}
try {
    $start=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$Handle)
    $walker=[System.Windows.Automation.TreeWalker]::RawViewWalker
    $queue=New-Object 'System.Collections.Generic.Queue[object]'
    $queue.Enqueue(@{element=$start;depth=0;path='0'})
    $count=0
    while($queue.Count -gt 0 -and $count -lt 96) {
        $entry=$queue.Dequeue();$element=$entry.element;$count++
        try {
            $cur=$element.Current
            $patterns=@($element.GetSupportedPatterns()|ForEach-Object {$_.ProgrammaticName})
            Emit @{event='node';path=$entry.path;class=$cur.ClassName;control=$cur.ControlType.ProgrammaticName;name=$cur.Name;automation_id=$cur.AutomationId;hwnd=$cur.NativeWindowHandle;pid=$cur.ProcessId;patterns=$patterns;rect=(DescribeRect @($cur.BoundingRectangle));offscreen=$cur.IsOffscreen}
            if($Kind -eq 'docx'){TextProbe $element $entry.path}
            else{GridProbe $element $entry.path}
            ScrollProbe $element $entry.path
            if($entry.depth -lt 8) {
                $child=$walker.GetFirstChild($element);$i=0
                while($null -ne $child -and $i -lt 40 -and $queue.Count -lt 96) {
                    $queue.Enqueue(@{element=$child;depth=$entry.depth+1;path="$($entry.path).$i"})
                    $i++;$child=$walker.GetNextSibling($child)
                }
            }
        } catch {Emit @{event='node_error';path=$entry.path;error=$_.Exception.Message}}
    }
    Emit @{event='complete';nodes=$count;remaining=$queue.Count}
} catch {Emit @{event='fatal';error=$_.Exception.Message};exit 1}
