using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace PetCalendarDesktop {
    // Regression checks for the 2026-11-15 review (docs/review-2026-11-15.md):
    // R1 a committed save is reported as saved, R3 alarms survive a locked ledger,
    // R4 D-day finds the real next date, R5 .ics COUNT is kept exactly,
    // and a month typed one digit at a time ("0" then "1") never throws or stores a partial date.
    // R6 the month title, toolbar buttons and bottom-bar texts never overlap in small windows or with large text.
    // R7 a sticky note whose autosave failed says so, saves again by itself once the file is free, and keeps its last saved text across a restart.
    internal static class ReliabilityTests {
        static int count;
        static void Check(bool value,string message){if(!value)throw new Exception(message);Console.WriteLine("PASS "+message);count++;}
        static string Temp(){var dir=Path.Combine(Path.GetTempPath(),"petcalendar-reliability-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(dir);return dir;}
        static CalendarEvent Event(string id,string date,string repeat="none",string until="",string[] excluded=null,int? reminder=null,string time=""){
            return new CalendarEvent{id=id,title="일정 "+id,startDate=date,endDate=date,startTime=time,endTime="",category="work",note="",repeat=repeat,repeatUntil=until,reminder=reminder,pinned=false,pinnedDate="",completedDates=new string[0],excludedDates=excluded??new string[0]};
        }
        // Holds a file open for reading only, so StateStore.Atomic cannot replace it.
        static FileStream Lock(string path){return new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read);}

        [STAThread] static int Main(string[] args){
            try{
                ToastLifetime();Dday();UpcomingAddDate();UpcomingFollowsMidnight();OverdueRepeatToToday();Ics();IcsDuplicates();IcsRepeatDates();LeapDayIcs();DateTyping();TimeTyping();TaskShortcuts();TaskRowsReuse();ToolbarLayout();DayHeaderLayout();WeekYear();DayCellAccessibility();TaskCheckAccessibility();MonthChipClicks();PetShutdownAndFocusDrag();SilentPet();ReleaseVersionRedirect();ReleaseInstallerHash();ReleaseDownloadProgress();Backups();BackupFolderChange();BackupQueuedAfterFolderChange();WidgetBackupBounds();WheelSteps();PopupWheels();KeyboardTimePicker();StickyNoteSaveRetry();StickyNoteBounds();Task.Run(()=>AlarmCatchUp()).Wait();Task.Run(()=>Saves()).Wait();
                Console.WriteLine(count+" reliability checks passed");return 0;
            }catch(Exception error){Console.WriteLine("FAIL "+(error is AggregateException?error.InnerException.Message:error.Message));return 1;}
        }

        static void ToastLifetime(){
            string dir=Temp();
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,new StateStore(dir),new UiPrefs(dir,true)){Dock=DockStyle.Fill};
                    form.Controls.Add(view);
                    var expired=Toasts.Show("Expires while hidden","","info",1);
                    Check(!expired.IsHandleCreated,"a toast queued while the calendar is hidden has no window handle");
                    var wait=System.Diagnostics.Stopwatch.StartNew();
                    while(!expired.IsDisposed&&wait.ElapsedMilliseconds<3000){
                        Application.DoEvents();
                        System.Threading.Thread.Sleep(10);
                    }
                    Check(expired.IsDisposed,"a toast can expire before the calendar is shown");

                    var undone=Toasts.Show("Undo while hidden","","info",60000);
                    undone.Entry=new object();
                    Toasts.CloseFor(undone.Entry);
                    var pending=Toasts.Show("Still current","","info",60000);
                    form.Show();
                    Toasts.SetVisible(true);
                    Check(undone.IsDisposed&&pending.Visible&&Toasts.Count==1,"showing the calendar displays only the current toast");
                    Toasts.SetVisible(false);
                    Toasts.SetVisible(true);
                    Check(pending.Visible,"a current toast is shown again after being hidden");
                    pending.Dispose();
                    Check(Toasts.Count==0,"disposing a displayed toast removes it from the stack");
                }
            }finally{Directory.Delete(dir,true);}
        }

        static void Dday(){
            // R4: 2024-02-29 yearly, 2027-02-28 excluded, seen from 2026-03-01: next is 2028-02-29.
            var leap=Event("leap","2024-02-29","yearly",excluded:new[]{"2027-02-28"});
            Check(Rules.DdayOccurrence(leap,"2026-03-01").startDate=="2028-02-29","yearly D-day skips an excluded year and lands on the next real date");
            var weekly=Event("weekly","2026-01-05","weekly",excluded:Enumerable.Range(0,20).Select(i=>Rules.AddDays("2026-03-02",7*i)).ToArray());
            Check(Rules.DdayOccurrence(weekly,"2026-03-01").startDate==Rules.AddDays("2026-03-02",140),"weekly D-day looks past twenty excluded weeks");
            var ended=Event("ended","2026-01-01","monthly","2026-06-30");
            Check(Rules.DdayOccurrence(ended,"2026-11-15").startDate=="2026-06-01","an ended series counts down to its last date");
            var allGone=Event("gone","2026-01-01","yearly","2027-12-31",new[]{"2026-01-01","2027-01-01"});
            Check(Rules.DdayOccurrence(allGone,"2026-11-15").startDate=="2026-01-01","a series with no dates left keeps its start date");
            // A pinned occurrence that has passed hands D-day to the next real date; one still ahead stays pinned.
            var passed=Event("passed","2026-11-01","daily");passed.pinnedDate="2026-11-15";
            Check(Rules.DdayOccurrence(passed,"2026-11-16").startDate=="2026-11-16","a pinned occurrence that has passed moves D-day to the next date");
            var ahead=Event("ahead","2026-11-01","daily");ahead.pinnedDate="2026-11-20";
            Check(Rules.DdayOccurrence(ahead,"2026-11-16").startDate=="2026-11-20","a pinned occurrence still ahead keeps D-day");
            var skipped=Event("skipped","2026-11-02","weekly",excluded:new[]{"2026-11-16"});skipped.pinnedDate="2026-11-09";
            Check(Rules.DdayOccurrence(skipped,"2026-11-16").startDate=="2026-11-23","a passed pinned occurrence moves past an excluded date to the next one");
            var endedPinned=Event("endedPinned","2026-11-01","daily","2026-11-14");endedPinned.pinnedDate="2026-11-10";
            Check(Rules.DdayOccurrence(endedPinned,"2026-11-16").startDate=="2026-11-14","a passed pinned occurrence of an ended series counts down to its last date");
            DdayChoiceFollowsToday();
            DdayChoiceClicks();
            DdayChoiceKeyboard();
            DdayChoiceWheel();
        }

        // The D-day picker judges pinned dates by the real today, not by the date selected in the calendar:
        // a pinned occurrence still ahead of today stays the row even when the calendar is set far past it.
        static void DdayChoiceFollowsToday(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    string today=Rules.Key(DateTime.Today);
                    var daily=Event("picker","2000-01-01","daily");daily.pinned=true;daily.pinnedDate=Rules.AddDays(today,3);
                    view.state.events=new[]{daily};
                    view.selected=Rules.AddDays(today,30);
                    var list=new ChoiceList(view);list.Rebuild();
                    var rows=(List<Occurrence>)typeof(ChoiceList).GetField("rows",BindingFlags.NonPublic|BindingFlags.Instance).GetValue(list);
                    Check(rows.Count==1&&rows[0].startDate==Rules.AddDays(today,3),"the D-day picker keeps a pinned occurrence still ahead of today when the calendar is set later");
                }
            }finally{Directory.Delete(dir,true);}
        }

        // The D-day picker works without a mouse: Down/Up move the highlighted row (showing more rows past the visible ones),
        // and Enter chooses the highlighted schedule exactly like a click does.
        static void DdayChoiceKeyboard(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    view.ApiCall=(method,path,body,version,force)=>new TaskCompletionSource<ApiResponse>().Task;
                    string today=Rules.Key(DateTime.Today);
                    view.state.events=new[]{Event("key1",Rules.AddDays(today,1)),Event("key2",Rules.AddDays(today,2)),Event("key3",Rules.AddDays(today,3))};
                    view.limits["dday"]=2;
                    var list=new ChoiceList(view){Size=new Size(400,600)};list.Rebuild();
                    var keyDown=typeof(ChoiceList).GetMethod("OnKeyDown",BindingFlags.NonPublic|BindingFlags.Instance);
                    var keyIndex=typeof(ChoiceList).GetField("keyIndex",BindingFlags.NonPublic|BindingFlags.Instance);
                    Action<Keys> press=k=>keyDown.Invoke(list,new object[]{new KeyEventArgs(k)});
                    Func<int> highlighted=()=>(int)keyIndex.GetValue(list);
                    press(Keys.Down);
                    Check(highlighted()==0,"the D-day picker highlights the first schedule with the Down key");
                    press(Keys.Down);press(Keys.Down);
                    Check(highlighted()==2&&view.limits["dday"]==2+CalendarView.pageSizes["dday"],"the D-day picker shows more rows when the highlight moves past the visible ones");
                    press(Keys.Up);
                    Check(highlighted()==1&&!view.Saving,"the Up key moves the D-day highlight back without choosing");
                    press(Keys.Enter);
                    Check(view.Saving&&view.state.events.Any(e=>e.pinned&&e.id=="key2"),"Enter chooses the highlighted D-day schedule like a click");
                }
            }finally{Directory.Delete(dir,true);}
        }

        // Wheel scrolling moves the list, not the highlight: a highlighted row scrolled out of view is cleared, and Enter never picks a row that is not shown.
        static void DdayChoiceWheel(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    view.ApiCall=(method,path,body,version,force)=>new TaskCompletionSource<ApiResponse>().Task;
                    string today=Rules.Key(DateTime.Today);
                    view.state.events=Enumerable.Range(1,6).Select(i=>Event("wheel"+i,Rules.AddDays(today,i))).ToArray();
                    view.limits["dday"]=6;
                    var flags=BindingFlags.Instance|BindingFlags.Public|BindingFlags.NonPublic;
                    var keyDown=typeof(ChoiceList).GetMethod("OnKeyDown",flags);
                    var keyIndex=typeof(ChoiceList).GetField("keyIndex",flags);
                    var scroll=typeof(ChoiceList).GetField("scroll",flags);
                    var wheel=typeof(ChoiceList).GetMethod("OnMouseWheel",flags);
                    // A short list is painted once so the scrollbar knows the content height; the window is shorter than the rows.
                    Func<ChoiceList> makeList=()=>{
                        var l=new ChoiceList(view){Size=new Size(400,300)};l.Rebuild();
                        var paint=typeof(ChoiceList).GetMethod("OnPaint",flags);
                        using(var bmp=new Bitmap(400,300))using(var g=Graphics.FromImage(bmp))paint.Invoke(l,new object[]{new PaintEventArgs(g,new Rectangle(0,0,400,300))});
                        return l;};
                    Action<ChoiceList,int> pressDown=(l,times)=>{for(int i=0;i<times;i++)keyDown.Invoke(l,new object[]{new KeyEventArgs(Keys.Down)});};
                    Action<ChoiceList> pressEnter=l=>keyDown.Invoke(l,new object[]{new KeyEventArgs(Keys.Enter)});

                    var hidden=makeList();pressDown(hidden,3);
                    Check((int)keyIndex.GetValue(hidden)==2,"the D-day picker highlights the third schedule before the wheel scrolls");
                    hidden.Offset=400;
                    pressEnter(hidden);
                    Check(!view.Saving&&!view.state.events.Any(e=>e.pinned),"Enter does not choose a highlighted D-day row that is scrolled out of view");

                    // The first row is the one that leaves the window completely when the list goes to its end.
                    var scrolled=makeList();pressDown(scrolled,1);
                    Check((int)keyIndex.GetValue(scrolled)==0,"the D-day picker highlights the first schedule before the wheel scrolls to the end");
                    var model=(ScrollModel)scroll.GetValue(scrolled);
                    wheel.Invoke(scrolled,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-1200)});
                    Pump(()=>scrolled.Offset==model.Max,3000);
                    Check(model.Max>0&&scrolled.Offset==model.Max,"the wheel scrolls the D-day list to its end");
                    Check((int)keyIndex.GetValue(scrolled)==-1,"a wheel scroll that moves the highlighted D-day row out of view clears the highlight");
                    pressEnter(scrolled);
                    Check(!view.Saving&&!view.state.events.Any(e=>e.pinned),"Enter after a wheel scroll does not choose a D-day row that is no longer shown");
                }
            }finally{Directory.Delete(dir,true);}
        }

        // The "다가오는 7일" dialog lists today plus six days. Its add button opens the editor on the selected date only when
        // that date is in the list; a date outside it (past, or more than six days ahead) falls back to today.
        static void UpcomingAddDate(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    string today=Rules.Key(DateTime.Today);
                    Func<string,string> addDate=selected=>{
                        view.selected=selected;var dialog=new UpcomingDialog(view);dialog.Show(null);
                        try{Field<Btn>(dialog,"add").PerformClick();return Field<DateField>(DialogForm.Open.OfType<EventDialog>().Single(),"start").Value;}
                        finally{foreach(var d in DialogForm.Open.ToArray())d.CloseDialog();}
                    };
                    Check(addDate(today)==today,"the upcoming dialog adds on the selected date when it is today");
                    Check(addDate(Rules.AddDays(today,6))==Rules.AddDays(today,6),"the upcoming dialog adds on the selected date when it is the last listed day");
                    Check(addDate(Rules.AddDays(today,7))==today,"the upcoming dialog adds on today when the selected date is past the seven listed days");
                    Check(addDate(Rules.AddDays(today,-1))==today,"the upcoming dialog adds on today when the selected date is before the list");
                }
            }finally{Directory.Delete(dir,true);}
        }
        // A window left open past midnight: the list moves to the new today (six days ahead), and the add button uses that range.
        static void UpcomingFollowsMidnight(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    string first=Rules.Key(DateTime.Today),next=Rules.AddDays(first,1);string current=first;
                    var dialog=new UpcomingDialog(view,()=>current);dialog.Show(null);
                    var list=Field<DayList>(dialog,"list");Func<string[]> shown=()=>Field<string[]>(list,"keys");
                    Check(shown()[0]==first&&shown()[6]==Rules.AddDays(first,6),"the upcoming list starts on today and covers seven days");
                    current=next;view.Render();
                    Check(shown()[0]==next&&shown()[6]==Rules.AddDays(next,6),"the upcoming list moves to the new today after midnight while the window stays open");
                    Func<string,string> addDate=selected=>{
                        view.selected=selected;Field<Btn>(dialog,"add").PerformClick();
                        try{return Field<DateField>(DialogForm.Open.OfType<EventDialog>().Single(),"start").Value;}
                        finally{foreach(var d in DialogForm.Open.OfType<EventDialog>().ToArray())d.CloseDialog();}
                    };
                    Check(addDate(first)==next,"after midnight the add button does not use the old first day, which is now before the list");
                    Check(addDate(Rules.AddDays(next,6))==Rules.AddDays(next,6),"after midnight the add button uses the selected date when it is the new last listed day");
                    Check(addDate(Rules.AddDays(next,7))==next,"after midnight the add button falls back to the new today past the list");
                    foreach(var d in DialogForm.Open.ToArray())d.CloseDialog();
                }
            }finally{Directory.Delete(dir,true);}
        }
        // Moving a missed repeat to today: a series that already lands on today keeps that one occurrence (no copy),
        // a series that does not gets one copy, and the moved dates stay out of the series either way.
        static void OverdueRepeatToToday(){
            string today="2026-11-16";
            var daily=Event("daily","2026-11-10","daily");
            var dailyState=new CalendarState{events=new[]{daily}};
            CalendarView.MoveToTodayIn(dailyState,Rules.Occurrences(new[]{daily},"2026-11-14","2026-11-15"),today);
            Check(dailyState.events.Length==1&&Rules.Occurrences(dailyState.events,today,today).Count==1,"a missed daily repeat moved to today does not double today's occurrence");
            Check(Rules.Occurrences(dailyState.events,"2026-11-14","2026-11-15").Count==0&&Rules.Occurrences(dailyState.events,"2026-11-17","2026-11-17").Count==1,"the moved daily dates stay out of the series and later days keep repeating");
            var weekly=Event("weekly","2026-11-10","weekly");
            var weeklyState=new CalendarState{events=new[]{weekly}};
            CalendarView.MoveToTodayIn(weeklyState,Rules.Occurrences(new[]{weekly},"2026-11-10","2026-11-10"),today);
            Check(weeklyState.events.Length==2&&weeklyState.events.Any(e=>e.repeat=="none"&&e.startDate==today&&e.endDate==today),"a missed weekly repeat moved to a day it does not land on makes one copy for today");
            Check(Rules.Occurrences(weeklyState.events,today,today).Count==1&&Rules.Occurrences(weeklyState.events,"2026-11-10","2026-11-10").Count==0&&Rules.Occurrences(weeklyState.events,"2026-11-17","2026-11-17").Count==1,"after the copy the weekly series keeps its later dates and today shows once");
        }

        // Only the left button picks a D-day row or expands "더 보기"; a right click on either must do nothing.
        static void DdayChoiceClicks(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    // The save request never finishes, so the choice stays in its optimistic state and nothing is written.
                    view.ApiCall=(method,path,body,version,force)=>new TaskCompletionSource<ApiResponse>().Task;
                    string today=Rules.Key(DateTime.Today);
                    view.state.events=new[]{Event("click1",Rules.AddDays(today,1)),Event("click2",Rules.AddDays(today,2))};
                    // One visible row puts the "더 보기" row right below it, so both hit points are near the top.
                    view.limits["dday"]=1;
                    var list=new ChoiceList(view){Size=new Size(400,600)};list.Rebuild();
                    var at=typeof(ChoiceList).GetMethod("At",BindingFlags.NonPublic|BindingFlags.Instance);
                    var mouseUp=typeof(ChoiceList).GetMethod("OnMouseUp",BindingFlags.NonPublic|BindingFlags.Instance);
                    Point? rowAt=null,moreAt=null;
                    for(int y=0;y<600;y++){
                        var p=new Point(20,y);var args=new object[]{p,false};int i=(int)at.Invoke(list,args);bool more=(bool)args[1];
                        if(rowAt==null&&i==0&&!more)rowAt=p;
                        if(moreAt==null&&more)moreAt=p;
                    }
                    Check(rowAt.HasValue&&moreAt.HasValue,"the D-day picker has a row and a more row to click");
                    Action<MouseButtons,Point> click=(button,p)=>mouseUp.Invoke(list,new object[]{new MouseEventArgs(button,1,p.X,p.Y,0)});
                    var before=view.state;
                    click(MouseButtons.Right,moreAt.Value);
                    Check(view.limits["dday"]==1,"a right click on the D-day more row does not expand the list");
                    click(MouseButtons.Right,rowAt.Value);
                    Check(!view.Saving&&ReferenceEquals(view.state,before)&&!view.state.events.Any(e=>e.pinned),"a right click on a D-day row does not choose it");
                    click(MouseButtons.Left,moreAt.Value);
                    Check(view.limits["dday"]==1+CalendarView.pageSizes["dday"],"a left click on the D-day more row still expands the list");
                    click(MouseButtons.Left,rowAt.Value);
                    Check(view.Saving&&view.state.events.Any(e=>e.pinned&&e.id=="click1"),"a left click on a D-day row still chooses it");
                }
            }finally{Directory.Delete(dir,true);}
        }

        // Typing into an existing date's month goes through the real key handlers, as a keyboard would.
        // R6: at 800×600 and with large text, the month title shares no pixels with the toolbar buttons or the bottom
        // count, the bottom hint is dropped before it can reach the count, and the buttons still work after the layout changes.
        static bool Drawn(Rectangle a,Rectangle b){return a.Width>0&&b.Width>0&&a.IntersectsWith(b);}

        static void DayHeaderLayout(){
            // The time, category name and D-day tag of an event row never paint over each other, from narrow cards to normal ones.
            var small=Ui.Font(1,11,400,null,null);var cat=Ui.Font(1,11,400,null,"긴 사용자 분류 이름 · D-day");
            int timeW=Ui.Width("10:00 – 11:00",small),nameW=Ui.Width("긴 사용자 분류 이름",cat),tagW=Ui.Width(" · D-day",cat),gap=8,minName=24,x=10;
            bool overlap=false,outside=false,tagCut=false,nameCut=false;
            // Rectangle.IntersectsWith also reports a zero-width slot as overlapping, so only drawn pieces are compared.
            // A row narrower than the D-day tag cannot hold it at all, so the sweep starts at the tag width.
            for(int width=tagW;width<=420;width++){
                var r=CalendarView.DayHeaderRects(x,5,width,20,timeW,nameW,tagW,gap,minName);var time=r[0];var name=r[1];var tag=r[2];
                overlap|=Drawn(time,name)||Drawn(time,tag)||Drawn(name,tag);
                outside|=time.Left<x||tag.Right>x+width||(name.Width>0&&(name.Left<x||name.Right>tag.Left));
                tagCut|=tag.Width!=tagW;
                nameCut|=name.Width>0&&name.Width<minName&&name.Width<nameW;
            }
            Check(!overlap,"event header time, category and D-day never overlap at any card width");
            Check(!outside,"event header pieces stay inside the card row");
            Check(!tagCut,"D-day tag is never cut, even in a narrow card");
            Check(!nameCut,"category name is either whole or at least the minimum visible width");
            var wide=CalendarView.DayHeaderRects(x,5,timeW+gap+nameW+tagW,20,timeW,nameW,tagW,gap,minName);
            Check(wide[1].Width==nameW&&wide[0].Width>=timeW&&wide[2].Width==tagW,"normal card keeps the full category name and D-day tag");
            var narrow=CalendarView.DayHeaderRects(x,5,timeW+gap+tagW+minName,20,timeW,nameW,tagW,gap,minName);
            Check(narrow[1].Width==minName&&narrow[0].Width==timeW,"narrow card cuts the category name with an ellipsis instead of overlapping");
            var tiny=CalendarView.DayHeaderRects(x,5,timeW+gap+tagW,20,timeW,nameW,tagW,gap,minName);
            Check(tiny[1].Width==0&&tiny[0].Right<=tiny[2].Left&&tiny[2].Width==tagW,"too narrow for the name drops it and keeps the time and D-day tag apart");
        }

        static void ToolbarLayout(){
            string dir=Temp();var store=new StateStore(dir);var scale=DesktopTheme.TextScale;var bold=DesktopTheme.BoldText;
            try{
                // 800×600 is the host's MinimumSize (Host.cs), so it is the narrowest window the layout has to support.
                foreach(var size in new[]{new Size(800,600),new Size(1280,800)})foreach(var large in new[]{false,true})foreach(var week in new[]{false,true}){
                    DesktopTheme.TextScale=large?2:0;DesktopTheme.BoldText=large;
                    string where=size.Width+"x"+size.Height+(large?" large text":"")+(week?" week view":" month view");
                    using(var form=new Form{ClientSize=size}){
                        var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                        view.SetWeekView(week);view.Update();Application.DoEvents();view.Update();
                        var bounds=new Rectangle(0,0,view.Width,view.Height);var toolbar=view.ToolbarBox;var title=view.ToolbarTitleBox;var buttons=view.ToolbarHits();
                        Check(buttons.Count==6,"all six toolbar buttons are laid out ("+where+")");
                        // Full is the unclipped rect, so a button pushed past the toolbar is caught instead of being cut down to fit.
                        var clashing=buttons.Where(b=>title.IntersectsWith(b.Full)||!toolbar.Contains(b.Full)).Select(b=>b.Id).ToList();
                        Check(clashing.Count==0&&bounds.Contains(title),"the month title and toolbar buttons do not overlap or leave the toolbar ("+where+", two rows: "+view.ToolbarTwoRows+(clashing.Count>0?"; "+string.Join(",",clashing):"")+")");
                        Check(buttons.All(b=>b.Focusable&&b.Click!=null),"toolbar buttons stay in the keyboard tab order ("+where+")");
                        var hint=view.BottomHintBox;var count=view.BottomCountBox;
                        Check(bounds.Contains(count)&&(hint.IsEmpty||!hint.IntersectsWith(count)),"the bottom hint never overlaps the schedule count ("+where+")");
                        var before=view.selected;buttons.Single(b=>b.Id=="next-month").Click();
                        Check(view.selected!=before,"the next button still moves the calendar ("+where+")");
                        buttons.Single(b=>b.Id=="view-week").Click();
                        Check(view.weekView,"the week button still switches the view ("+where+")");
                    }
                }
            }finally{DesktopTheme.TextScale=scale;DesktopTheme.BoldText=bold;Directory.Delete(dir,true);}
            Console.WriteLine("PASS R6 toolbar layout checks in both view modes, normal and large text");
        }

        // R7: the week view names the year in its title, its short title and its bottom count, and a week across a
        // year end shows both years, so a December/January week cannot be mistaken for the other year's week.
        static void WeekYear(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    view.SetWeekView(true);
                    view.selected="2026-12-30";
                    Check(view.WeekLabel()=="2026년 12월 27일 – 2027년 1월 2일","the week title names both years when the week crosses a year end");
                    Check(view.WeekLabelShort()=="2026 12/27–2027 1/2","the short week title keeps both years when the week crosses a year end");
                    Check(view.WeekCount().StartsWith("2026 12/27 – 2027 1/2 · ",StringComparison.Ordinal),"the bottom count names both years when the week crosses a year end");
                    view.selected="2026-11-16";
                    Check(view.WeekLabel()=="2026년 11월 15일 – 21일","the week title names the year inside one month");
                    Check(view.WeekLabelShort()=="2026 11/15–21","the short week title names the year inside one month");
                    Check(view.WeekCount().StartsWith("2026 11/15 – 11/21 · ",StringComparison.Ordinal),"the bottom count names the year inside one month");
                }
            }finally{Directory.Delete(dir,true);}
            Console.WriteLine("PASS R7 week view titles and counts show the year");
        }

        // Screen readers get one element per shown date: a full-date name, the selected state, a select action,
        // and a tree that follows the month. Checked through the AccessibleObject API only, with no mouse input.
        static void DayCellAccessibility(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;
                    // Set before the first layout so the month index is built with this event.
                    view.state.events=new[]{Event("cell","2026-11-20")};
                    form.Controls.Add(view);form.Show();
                    var flags=BindingFlags.Instance|BindingFlags.NonPublic|BindingFlags.Public;
                    view.JumpTo("2026-11-16");
                    var root=view.AccessibilityObject;
                    int inputs=view.Controls.Count;
                    Func<int,AccessibleObject> cell=i=>root.GetChild(inputs+i);
                    var inputNames=Enumerable.Range(0,inputs).Select(i=>root.GetChild(i).Name).ToList();
                    Check(inputNames.Contains("일정 제목과 메모 검색")&&inputNames.Contains("새 할 일")&&inputNames.Contains("할 일 마감일"),"the search box and new-task inputs stay in the accessibility tree");
                    Check(root.GetChildCount()==inputs+35,"the November 2026 grid exposes its 35 shown dates after the inputs");
                    Check(cell(0).Name.StartsWith("2026년 11월 1일 일요일",StringComparison.Ordinal),"the first shown date is named with its full date");
                    Check(cell(15).Name.StartsWith("2026년 11월 16일 월요일",StringComparison.Ordinal)&&cell(19).Name.Contains("일정 1개"),"each date names its weekday and schedule count");
                    Check(cell(15).State.HasFlag(AccessibleStates.Selected)&&!cell(19).State.HasFlag(AccessibleStates.Selected),"only the selected date has the selected state");
                    var todayNames=Enumerable.Range(0,35).Select(i=>cell(i).Name).Where(n=>n.Contains("오늘")).ToList();
                    Check(todayNames.Count<=1&&todayNames.All(n=>n.StartsWith(DateTime.Today.ToString("yyyy년 M월 d일",Rules.Korean),StringComparison.Ordinal)),"today is the only date named as today");
                    cell(19).DoDefaultAction();
                    Check(view.selected=="2026-11-20"&&cell(19).State.HasFlag(AccessibleStates.Selected)&&!cell(15).State.HasFlag(AccessibleStates.Selected),"the default action selects that date");
                    Check(ReferenceEquals(cell(0).Navigate(AccessibleNavigation.Next),cell(1)),"reading order moves from one date to the next");
                    typeof(CalendarView).GetMethod("MonthMove",flags).Invoke(view,new object[]{1});
                    Check(root.GetChildCount()==inputs+35&&cell(0).Name.StartsWith("2026년 11월 29일 일요일",StringComparison.Ordinal),"after a month move the tree shows the new grid");
                    Check(cell(0).Name.Contains("다른 달")&&!cell(2).Name.Contains("다른 달")&&cell(2).State.HasFlag(AccessibleStates.Selected),"dates from other months are marked and the first of the month is selected");
                    view.SetWeekView(true);
                    Check(root.GetChildCount()==inputs+7&&cell(0).Name.StartsWith("2026년 11월 29일 일요일",StringComparison.Ordinal)&&cell(2).Name.StartsWith("2026년 12월 1일 화요일",StringComparison.Ordinal),"the week view exposes its seven shown dates after the inputs");
                    Check(cell(2).State.HasFlag(AccessibleStates.Selected)&&!cell(3).State.HasFlag(AccessibleStates.Selected)&&Enumerable.Range(0,7).All(i=>!cell(i).Name.Contains("다른 달")),"the week view marks the selected day and does not mark other months");
                    cell(3).DoDefaultAction();
                    Check(view.selected=="2026-12-02"&&cell(3).State.HasFlag(AccessibleStates.Selected)&&!cell(2).State.HasFlag(AccessibleStates.Selected),"the week view default action selects that day");
                    typeof(CalendarView).GetMethod("PageMove",flags).Invoke(view,new object[]{1});
                    Check(root.GetChildCount()==inputs+7&&cell(0).Name.StartsWith("2026년 12월 6일 일요일",StringComparison.Ordinal)&&cell(6).Name.StartsWith("2026년 12월 12일 토요일",StringComparison.Ordinal),"after a week move the tree shows the new week");
                    view.SetWeekView(false);
                    Check(root.GetChildCount()==inputs+35&&cell(0).Name.StartsWith("2026년 11월 29일 일요일",StringComparison.Ordinal),"back in month view the month grid is exposed again");
                }
            }finally{Directory.Delete(dir,true);}
            Console.WriteLine("PASS calendar dates are exposed to screen readers with names, states and a select action");
        }

        // Each shown task checkbox is a check button named with its title, due date and completion state. Its default action
        // toggles completion. Checked through the AccessibleObject API only, with no mouse input.
        static void TaskCheckAccessibility(){
            string dir=Temp();var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    // Saved through the store first, because a completion is saved from the store's copy of the state.
                    var seeded=new CalendarState();seeded.settings.hideCompleted=false;
                    seeded.tasks=new[]{
                        new CalendarTask{id="report",title="보고서 제출",dueDate="2026-11-20",createdAt="00000001",done=false},
                        new CalendarTask{id="water",title="물 마시기",dueDate="",createdAt="00000002",done=true}};
                    Task.Run(()=>store.Save(Codec.Json(seeded),h=>Task.FromResult(0)).GetAwaiter().GetResult()).Wait();
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;
                    form.Controls.Add(view);form.Show();view.JumpTo("2026-11-16");view.Update();
                    var root=view.AccessibilityObject;
                    var checks=Enumerable.Range(0,root.GetChildCount()).Select(i=>root.GetChild(i)).Where(c=>c.Role==AccessibleRole.CheckButton).ToList();
                    Check(checks.Count==2,"each shown task exposes one checkbox in the accessibility tree");
                    var report=checks[0];var water=checks[1];
                    Check(report.Name=="보고서 제출, 마감 2026년 11월 20일, 미완료"&&!report.State.HasFlag(AccessibleStates.Checked),"an open task is named with its title, due date and incomplete state");
                    Check(water.Name=="물 마시기, 완료됨"&&water.State.HasFlag(AccessibleStates.Checked),"a completed task is named as completed and has the checked state");
                    Check(report.DefaultAction=="완료 표시"&&water.DefaultAction=="완료 취소","the default action says whether it marks or unmarks the task");
                    // The completion is saved through the API, which writes to the store as the host does.
                    view.ApiCall=(m,p,b,v,f)=>Task.Run(async()=>{await store.Save(b,h=>Task.FromResult(0));return new ApiResponse(200,new Dictionary<string,object>{{"version",1}});});
                    report.DoDefaultAction();
                    for(int i=0;i<500&&view.Saving;i++){Application.DoEvents();System.Threading.Thread.Sleep(10);}
                    Check(view.state.tasks.First(t=>t.id=="report").done&&report.State.HasFlag(AccessibleStates.Checked)&&report.Name.EndsWith(", 완료됨",StringComparison.Ordinal),"the default action completes the task and the checkbox reports it");
                }
            }finally{Directory.Delete(dir,true);}
            Console.WriteLine("PASS task checkboxes are exposed to screen readers with names, checked states and a completion action");
        }

        static void MonthChipClicks(){
            string dir=Temp();var store=new StateStore(dir);
            const string day="2026-06-10";
            var flags=BindingFlags.Instance|BindingFlags.NonPublic;
            try{
                var seeded=new CalendarState{events=Enumerable.Range(1,12).Select(i=>Event("event-"+i,day)).ToArray()};
                Task.Run(()=>store.Save(Codec.Json(seeded),h=>Task.FromResult(0))).Wait();
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true)){Dock=DockStyle.Fill};
                    form.Controls.Add(view);form.Show();view.SetWeekView(false);view.JumpTo(day);view.Update();
                    var hits=(List<Hit>)typeof(CalendarView).GetField("hits",flags).GetValue(view);
                    var chips=hits.Where(h=>h.Id.StartsWith("chip-"+day+"-")&&h.Id.EndsWith("-check")).ToList();
                    Check(chips.Count>=4&&hits.Any(h=>h.Id=="cell-"+day+"-more"),"the month displays at least four events and retains overflow at 1280x800 (shown: "+chips.Count+")");
                    var check=chips[0];var edit=hits.Single(h=>h.Id==check.Id.Substring(0,check.Id.Length-6));
                    Check(!edit.Rect.IntersectsWith(check.Rect),"month checkbox and schedule editing use distinct hit regions");
                    view.ApiCall=(m,p,b,v,f)=>Task.Run(async()=>{await store.Save(b,h=>Task.FromResult(0));return new ApiResponse(200,new Dictionary<string,object>{{"version",1}});});
                    var mouse=new MouseEventArgs(MouseButtons.Left,1,check.Rect.X+check.Rect.Width/2,check.Rect.Y+check.Rect.Height/2,0);
                    typeof(CalendarView).GetMethod("OnMouseDown",flags).Invoke(view,new object[]{mouse});
                    typeof(CalendarView).GetMethod("OnMouseUp",flags).Invoke(view,new object[]{mouse});
                    for(int i=0;i<500&&view.Saving;i++){Application.DoEvents();System.Threading.Thread.Sleep(10);}
                    Check(view.state.events.Count(e=>Rules.Done(e,day))==1&&DialogForm.Open.Count==0,"clicking the month checkbox completes one schedule without opening its editor");
                }
            }finally{Directory.Delete(dir,true);}
        }

        static void PetShutdownAndFocusDrag(){
            string dir=Temp();var state=new CalendarState();
            var flags=BindingFlags.Instance|BindingFlags.NonPublic;
            var active=typeof(CalendarPets).GetField("active",flags);
            Action<Exception> fail=error=>{throw new Exception("pet restore failed",error);};
            try{
                using(var pets=new CalendarPets(dir,()=>state,fail,true)){
                    pets.Restore();pets.Add("dog");Application.DoEvents();pets.Home();
                    var live=(List<DesktopPet.PetHost>)active.GetValue(pets);
                    Check(live.Count==2&&live[0].Kind.Id=="cat","a new profile spawns one default cat before the user adds a pet");
                    var pet=live[1];var cat=pet.Cat;
                    FocusMode.Start(TimeSpan.FromMinutes(25));
                    double now=DesktopPet.World.Now;
                    typeof(DesktopPet.PetHost).GetField("systemHidden",flags).SetValue(pet,false);
                    typeof(DesktopPet.PetHost).GetField("nextWorld",flags).SetValue(pet,now+10);
                    cat.Grab();cat.Y-=140;double x=cat.X,y=cat.Y;
                    typeof(DesktopPet.PetHost).GetMethod("ReleaseDrag",flags).Invoke(pet,new object[]{300.0,-160.0});
                    Check(cat.Support==null&&!cat.Sleeping&&cat.State==DesktopPet.Pose.Fall,"a pet released in focus mode starts falling instead of sleeping in the air");
                    pet.Pulse(now+.1);
                    Check(cat.X==x&&cat.Y>y,"focus-mode release falls straight down without a fling");
                    for(int i=2;i<=20;i++)pet.Pulse(now+.1*i);
                    Check(cat.X==x&&cat.Support!=null&&cat.Sleeping,"the pet sleeps where it lands in focus mode");
                    double landed=cat.Y;pet.Pulse(now+2.1);
                    Check(cat.X==x&&cat.Y==landed,"the pet stays in place after landing in focus mode");
                    FocusMode.Stop();
                    foreach(var window in live.ToArray())
                        typeof(Form).GetMethod("OnFormClosed",flags).Invoke(window,new object[]{new FormClosedEventArgs(CloseReason.WindowsShutDown)});
                }
                using(var pets=new CalendarPets(dir,()=>state,fail)){
                    pets.Restore();
                    var live=(List<DesktopPet.PetHost>)active.GetValue(pets);
                    Check(live.Select(p=>p.Kind.Id).SequenceEqual(new[]{"cat","dog"}),"Windows shutdown preserves the entire roster for the next launch");
                    live[1].Close();
                    Check(pets.BackupPreferences().pets.Length==1,"sending a pet away still removes it from the persisted roster");
                }
            }finally{FocusMode.Stop();Directory.Delete(dir,true);}
        }

        static void SilentPet(){
            string dir=Temp();var state=new CalendarState();var errors=new List<Exception>();
            try{
                using(var pets=new CalendarPets(dir,()=>state,errors.Add,true)){
                    pets.Restore();pets.Add("dog");Application.DoEvents();pets.Home();
                    var live=Field<List<DesktopPet.PetHost>>(pets,"active");
                    // Fullscreen suppression depends on the foreground window on the test machine.
                    var hidden=typeof(DesktopPet.PetHost).GetField("systemHidden",BindingFlags.Instance|BindingFlags.NonPublic);
                    foreach(var pet in live){hidden.SetValue(pet,false);pet.Show();}
                    var speech=Field<PetSpeech>(pets,"speech");
                    var alerts=new List<Alarm>{new Alarm{id="alert",eventId="",title="일정 알림",body="테스트"}};
                    pets.Deliver(alerts);
                    var first=Field<DesktopPet.PetHost>(speech,"speaker");
                    Check(first!=null,"an existing pet displays the pending alarm before being muted");
                    var other=live.Single(p=>p!=first);
                    typeof(DesktopPet.PetHost).GetMethod("BuildMenu",BindingFlags.Instance|BindingFlags.NonPublic).Invoke(first,null);
                    var menu=Field<ContextMenuStrip>(first,"menu");
                    var options=menu.Items.OfType<ToolStripMenuItem>().Single(i=>i.Text=="성격").DropDownItems;
                    Check(options[4].Text.StartsWith("과묵함")&&options[5].Text=="말 안 함","the silent option is directly below the quietest personality");
                    ((ToolStripMenuItem)options[5]).PerformClick();
                    Check(first.IsSilent&&!first.SpeechHold,"selecting silence immediately clears this pet's current alarm bubble");
                    pets.Deliver(alerts);
                    Check(Field<DesktopPet.PetHost>(speech,"speaker")==other,"a talking pet takes over the pending alarm");
                    var chatter=Field<PetChatter>(speech,"chatter");
                    Check(((Array)chatter.Inspect()).Length==1,"the daily chatter scheduler only tracks the talking pet");
                    var life=Field<PetLife>(pets,"life");
                    life.Speak(first,"테스트");
                    Check(!life.Talking(first),"pet reactions cannot open a bubble for a silent pet");
                    pets.SetPersonality(other.Handle.ToInt64(),DesktopPet.PetHost.SilentPersonality);
                    pets.Deliver(alerts);
                    Check(!pets.CanNotify&&Field<DesktopPet.PetHost>(speech,"speaker")==null,"all-silent pets leave pending reminders to the desktop notification");
                    Check(CalendarPets.CheckBackup(pets.BackupPreferences()).pets.All(p=>p.personality==DesktopPet.PetHost.SilentPersonality),"silence is accepted in pet backups");
                }
                using(var pets=new CalendarPets(dir,()=>state,errors.Add)){
                    pets.Restore();
                    var live=Field<List<DesktopPet.PetHost>>(pets,"active");
                    Check(live.Count==2&&live.All(p=>p.IsSilent),"silence persists independently for both pets across restart");
                    pets.SetPersonality(live[0].Handle.ToInt64(),2);
                    Check(pets.CanNotify&&!live[0].IsSilent&&live[1].IsSilent&&errors.Count==0,"choosing a talking personality only resumes speech for that pet");
                }
            }finally{Directory.Delete(dir,true);}
        }

        static void ReleaseVersionRedirect(){
            const string release="/luke1546/PetCalendar/releases/tag/v";
            Check(ReleaseUpdates.ReadReleaseVersion(new Uri("https://github.com"+release+"4.1.1"))==new Version(4,1,1),"the update check reads a version from the public release redirect");
            Check(ReleaseUpdates.ReadReleaseVersion(new Uri(release+"4.2.0",UriKind.Relative))==new Version(4,2,0),"the update check accepts a relative release redirect");
            foreach(string url in new[]{"https://example.com"+release+"4.1.1","https://github.com/login","https://github.com"+release+"4.1.1-beta"}){
                bool accepted=true;try{ReleaseUpdates.ReadReleaseVersion(new Uri(url));}catch(InvalidDataException){accepted=false;}
                Check(!accepted,"the update check rejects an unrelated redirect: "+url);
            }
        }

        static void ReleaseInstallerHash(){
            const string asset="PetCalendar-Setup-4.1.3.exe";
            const string sha="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
            var manifest=new string('0',64)+"  PetCalendar-Portable-4.1.3.exe\r\n"+sha+"  "+asset+"\r\n";
            Check(ReleaseUpdates.ReadInstallerHash(manifest,asset)==sha,"the updater selects the checksum for the exact setup file");
            using(var sample=new MemoryStream(new byte[]{97,98,99})){ReleaseUpdates.VerifyInstallerHash(sample,sha);}
            bool invalid=false;
            try{using(var sample=new MemoryStream(new byte[]{97,98,100})){ReleaseUpdates.VerifyInstallerHash(sample,sha);}}catch(InvalidDataException){invalid=true;}
            Check(invalid,"a corrupt installer is rejected before it can run");
            invalid=false;
            try{ReleaseUpdates.ReadInstallerHash(manifest+sha+"  "+asset,asset);}catch(InvalidDataException){invalid=true;}
            Check(invalid,"the updater rejects an ambiguous checksum manifest");
        }

        static void ReleaseDownloadProgress(){
            var bytes=new byte[163840];var progress=new List<int?>();
            using(var input=new MemoryStream(bytes))
            using(var output=new MemoryStream()){
                ReleaseUpdates.CopyAsset(input,output,bytes.Length,bytes.Length,System.Threading.CancellationToken.None,progress.Add).GetAwaiter().GetResult();
                Check(progress.SequenceEqual(new int?[]{0,50,100})&&output.Length==bytes.Length,"download progress is based on bytes written to the installer file");
                input.Position=0;output.SetLength(0);progress.Clear();
                ReleaseUpdates.CopyAsset(input,output,bytes.Length,null,System.Threading.CancellationToken.None,progress.Add).GetAwaiter().GetResult();
                Check(progress.SequenceEqual(new int?[]{null})&&output.Length==bytes.Length,"an unknown download size is shown as indeterminate");
            }
        }

        static void DateTyping(){
            var flags=BindingFlags.Instance|BindingFlags.Public|BindingFlags.NonPublic;
            var keyDown=typeof(DateField).GetMethod("OnKeyDown",flags);var keyPress=typeof(DateField).GetMethod("OnKeyPress",flags);
            var field=new DateField();field.Value="2026-11-15";
            var seen=new List<string>();field.ValueChanged+=(s,e)=>seen.Add(field.Value);
            Action<KeyPressEventArgs> type=k=>keyPress.Invoke(field,new object[]{k});
            keyDown.Invoke(field,new object[]{new KeyEventArgs(Keys.Right)});
            type(new KeyPressEventArgs('0'));
            Check(seen.Count>0&&seen.Last()=="","a month typed as a lone 0 reads as no date and does not throw");
            type(new KeyPressEventArgs('1'));
            Check(field.Value=="2026-01-15","typing 01 into the month completes to 2026-01-15");
            type(new KeyPressEventArgs('0'));
            Check(field.Value=="","a day typed as a lone 0 is not stored as 2026-01-00");
            type(new KeyPressEventArgs('5'));
            Check(field.Value=="2026-01-05","typing 05 into the day completes to 2026-01-05");
        }

        // The time field's AM/PM segment takes 오전/오후 typed in Korean as well as a/p, and digits still fill the hour.
        static void TimeTyping(){
            var flags=BindingFlags.Instance|BindingFlags.Public|BindingFlags.NonPublic;
            var keyDown=typeof(TimeField).GetMethod("OnKeyDown",flags);var keyPress=typeof(TimeField).GetMethod("OnKeyPress",flags);
            Func<string,string> typed=text=>{
                var field=new TimeField();field.Value="09:00";
                keyDown.Invoke(field,new object[]{new KeyEventArgs(Keys.Left)});
                foreach(var c in text)keyPress.Invoke(field,new object[]{new KeyPressEventArgs(c)});
                return field.Value;
            };
            Check(typed("후")=="21:00","typing 후 in the AM/PM segment sets 오후 so 09:00 reads as 21:00");
            Check(typed("오후")=="21:00","typing 오후 (오 then 후) ends on 오후 and reads 09:00 as 21:00");
            Check(typed("오")=="09:00","typing 오 alone keeps 오전 and 09:00");
            Check(typed("오후오")=="09:00","typing 오 after 오후 switches back to 오전");
            Check(typed("p")=="21:00"&&typed("a")=="09:00","the English p and a keys still set 오후 and 오전");
            Check(typed("1")=="01:00","a digit typed in the AM/PM segment still fills the hour");
            Console.WriteLine("PASS the time field accepts Korean 오전/오후 keys next to the English a/p keys");
        }

        // R8: while the task due-date field has focus, Ctrl+C/V go to that field (not to schedule copy/paste),
        // Ctrl+Z/Y still reach undo and redo, the title box keeps all four, and the calendar keeps its shortcuts.
        static void TaskShortcuts(){
            string dir=Temp();var store=new StateStore(dir);var flags=BindingFlags.Instance|BindingFlags.NonPublic|BindingFlags.Public;
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();form.Activate();
                    var processKey=typeof(CalendarView).GetMethod("ProcessCmdKey",flags);
                    Func<Keys,bool> shortcut=k=>{var msg=Message.Create(view.Handle,0x0100,(IntPtr)(int)(k&Keys.KeyCode),IntPtr.Zero);return (bool)processKey.Invoke(view,new object[]{msg,k});};
                    var due=(Control)typeof(CalendarView).GetField("taskDue",flags).GetValue(view);
                    var title=(Control)typeof(CalendarView).GetField("taskTitle",flags).GetValue(view);
                    var keys=new[]{Keys.Control|Keys.C,Keys.Control|Keys.V,Keys.Control|Keys.Z,Keys.Control|Keys.Y};
                    var undoKeys=new[]{Keys.Control|Keys.Z,Keys.Control|Keys.Y,Keys.Control|Keys.Shift|Keys.Z};
                    due.Focus();Check(due.ContainsFocus,"the task due-date field can take focus in the test window");
                    Check(!shortcut(Keys.Control|Keys.C)&&!shortcut(Keys.Control|Keys.V),"Ctrl+C/V in the task due-date field stay with the field instead of running schedule copy and paste");
                    Check(undoKeys.All(shortcut),"Ctrl+Z/Y/Shift+Z in the task due-date field still run undo and redo as they do elsewhere");
                    title.Focus();Check(title.ContainsFocus&&keys.All(k=>!shortcut(k)),"Ctrl+C/V/Z/Y in the task title box stay with the box");
                    view.Focus();Check(!due.ContainsFocus&&!title.ContainsFocus&&shortcut(Keys.Control|Keys.C)&&shortcut(Keys.Control|Keys.V),"Ctrl+C and Ctrl+V still run schedule copy and paste outside the task text fields");
                }
            }finally{Directory.Delete(dir,true);}
            Console.WriteLine("PASS R8 task due-date field keeps Ctrl+C/V while focused, Ctrl+Z/Y still undo and redo, and schedule shortcuts work elsewhere");
        }

        // The task list is sorted once per state: repeated paints reuse the same rows, and a save, a completion or the
        // hide-completed setting refreshes them. With 10,000 tasks the order stays done-last, then due date, then creation time.
        static void TaskRowsReuse(){
            string dir=Temp();var store=new StateStore(dir);var flags=BindingFlags.Instance|BindingFlags.NonPublic|BindingFlags.Public;
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    var rowsMethod=typeof(CalendarView).GetMethod("TaskRows",flags);
                    Func<List<CalendarTask>> rows=()=>(List<CalendarTask>)rowsMethod.Invoke(view,null);
                    var tasks=Enumerable.Range(0,10000).Select(i=>new CalendarTask{id="task"+i,title="할 일 "+i,dueDate=i%3==0?"":Rules.AddDays("2026-11-01",i%40),createdAt=i.ToString("D8"),done=i%4==0}).ToArray();
                    var next=CalendarView.Clone(view.state);next.tasks=tasks;next.settings.hideCompleted=true;view.state=next;
                    var first=rows();
                    Check(ReferenceEquals(first,rows()),"repeated task-list reads reuse the sorted rows while the state is unchanged");
                    Check(first.Count==tasks.Count(t=>!t.done),"hiding completed tasks keeps only the open ones");
                    Func<CalendarTask,string> key=t=>(t.done?"1":"0")+"|"+(t.dueDate==""?"9999":t.dueDate)+"|"+t.createdAt;
                    Check(first.Zip(first.Skip(1),(a,b)=>string.CompareOrdinal(key(a),key(b))<=0).All(ok=>ok),"the sorted task rows keep the done, due date and creation order");
                    var added=CalendarView.Clone(view.state);added.tasks=added.tasks.Concat(new[]{new CalendarTask{id="new",title="새 할 일",dueDate="",createdAt="99999999",done=false}}).ToArray();view.state=added;
                    Check(rows().Any(t=>t.id=="new")&&!ReferenceEquals(rows(),first),"adding a task refreshes the sorted rows");
                    var completed=CalendarView.Clone(view.state);completed.tasks.First(t=>t.id=="new").done=true;view.state=completed;
                    Check(!rows().Any(t=>t.id=="new"),"completing a task while completed tasks are hidden removes it from the sorted rows");
                    var shown=CalendarView.Clone(view.state);shown.settings.hideCompleted=false;view.state=shown;
                    Check(rows().Count==10001&&rows().Any(t=>t.id=="new"),"showing completed tasks refreshes the sorted rows");
                }
            }finally{Directory.Delete(dir,true);}
            Console.WriteLine("PASS task rows are sorted once per state and refreshed by add, complete and the hide-completed setting");
        }

        // Two "지금 백업" runs in the same minute keep both files, and the newest-10 rule counts the files that exist.
        static void Backups(){
            string dir=Temp();string folder=Path.Combine(dir,"backups");var store=new StateStore(dir);
            try{
                var view=new CalendarView(null,store,new UiPrefs(dir,true));view.prefs.Value.backupFolder=folder;
                int calls=0;view.ApiCall=(m,p,b,v,f)=>Task.FromResult(new ApiResponse(200,new Dictionary<string,object>{{"version",1},{"run",++calls}}));
                string prefix=CalendarView.AutoBackupPrefix;Func<string,int,bool> holdsRun=(path,run)=>System.Text.RegularExpressions.Regex.IsMatch(File.ReadAllText(path),"\"run\"\\s*:\\s*"+run+"\\b");
                string first=view.RunAutoBackup(false).GetAwaiter().GetResult();
                string second=view.RunAutoBackup(false).GetAwaiter().GetResult();
                var made=Directory.GetFiles(folder,prefix+"*.json");
                Check(first!=null&&second!=null&&first!=second&&made.Length==2,"two backups in the same minute are two files");
                Check(holdsRun(first,1)&&holdsRun(second,2),"each file keeps the snapshot taken when it was made");
                // Ten older backups already present: the next run keeps the newest ten and drops the oldest.
                for(int i=0;i<10;i++)File.WriteAllText(Path.Combine(folder,prefix+"2026-10-"+(10+i).ToString("D2")+"-0900.json"),"{}");
                string third=view.RunAutoBackup(false).GetAwaiter().GetResult();
                var kept=Directory.GetFiles(folder,prefix+"*.json");
                Check(kept.Length==10&&kept.Contains(first)&&kept.Contains(second)&&kept.Contains(third)&&!kept.Contains(Path.Combine(folder,prefix+"2026-10-10-0900.json")),"the newest ten unique backups are kept and the oldest is dropped");
            }finally{try{Directory.Delete(dir,true);}catch(Exception){}}
            Console.WriteLine("PASS same-minute backups keep every file and the newest-10 rule holds");
        }

        // Picking a new backup folder backs up there at once, even when the old folder was backed up a moment ago.
        // Picking the same folder keeps the schedule, and a failed backup does not count as done.
        static void BackupFolderChange(){
            string dir=Temp();string oldFolder=Path.Combine(dir,"old"),newFolder=Path.Combine(dir,"new");var store=new StateStore(dir);
            try{
                // Shown in a form, as the other checks do, so a failed backup's toast has a window to appear in.
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    view.prefs.Value.backupFolder=oldFolder;view.prefs.Value.backupInterval="weekly";
                    view.ApiCall=(m,p,b,v,f)=>Task.FromResult(new ApiResponse(200,new Dictionary<string,object>{{"version",1}}));
                    Check(view.RunAutoBackup(false).GetAwaiter().GetResult()!=null&&!view.AutoBackupDue(),"a weekly backup in the old folder starts the schedule");
                    Check(view.SetBackupFolder(newFolder)&&view.prefs.Value.lastAutoBackup==""&&view.AutoBackupDue(),"a new backup folder makes the next backup due at once");
                    string made=view.RunAutoBackup(false).GetAwaiter().GetResult();
                    Check(made!=null&&Path.GetDirectoryName(made)==newFolder&&Directory.GetFiles(newFolder,CalendarView.AutoBackupPrefix+"*.json").Length==1,"the first backup goes to the new folder");
                    Check(!view.SetBackupFolder(newFolder.ToUpperInvariant())&&view.prefs.Value.lastAutoBackup!=""&&!view.AutoBackupDue(),"choosing the same folder again keeps the schedule");
                    string failing=Path.Combine(dir,"not-a-folder");File.WriteAllText(failing,"blocks the folder");
                    view.SetBackupFolder(failing);
                    // The failure's toast needs a real desktop window, which this check does not look at; the saved state is what it checks.
                    Toasts.Attach(null);
                    Check(view.RunAutoBackup(false).GetAwaiter().GetResult()==null&&view.prefs.Value.lastAutoBackup==""&&view.AutoBackupDue(),"a failed backup to the new folder does not count as done");
                }
            }finally{try{Directory.Delete(dir,true);}catch(Exception){}}
            Console.WriteLine("PASS a new backup folder starts its own schedule and the same folder keeps it");
        }

        // A folder changed while a backup is running gets its first backup right after that one ends: the running backup
        // stays in the old folder, and the new folder is backed up once, without waiting for the next periodic check.
        static void BackupQueuedAfterFolderChange(){
            string dir=Temp();string oldFolder=Path.Combine(dir,"old"),newFolder=Path.Combine(dir,"new");var store=new StateStore(dir);
            try{
                using(var form=new Form{ClientSize=new Size(1280,800)}){
                    var view=new CalendarView(null,store,new UiPrefs(dir,true));view.Dock=DockStyle.Fill;form.Controls.Add(view);form.Show();
                    view.prefs.Value.backupFolder=oldFolder;view.prefs.Value.backupInterval="weekly";
                    var gate=new TaskCompletionSource<ApiResponse>();int calls=0;
                    view.ApiCall=(m,p,b,v,f)=>{calls++;return calls==1?gate.Task:Task.FromResult(new ApiResponse(200,new Dictionary<string,object>{{"version",1}}));};
                    Task<string> running=view.RunAutoBackup(false);
                    view.SetBackupFolder(newFolder);
                    Check(view.RunAutoBackup(false).GetAwaiter().GetResult()==null&&calls==1,"a backup asked for while one runs returns at once and does not start a second run");
                    gate.SetResult(new ApiResponse(200,new Dictionary<string,object>{{"version",1}}));
                    Check(running.GetAwaiter().GetResult()!=null,"the running backup finishes in the old folder");
                    Check(calls==2&&Directory.GetFiles(oldFolder,CalendarView.AutoBackupPrefix+"*.json").Length==1&&Directory.GetFiles(newFolder,CalendarView.AutoBackupPrefix+"*.json").Length==1,"the new folder gets exactly one backup after the running one ends");
                    Check(view.prefs.Value.lastAutoBackup!=""&&!view.AutoBackupDue(),"the new folder's schedule starts from its own backup");
                }
            }finally{try{Directory.Delete(dir,true);}catch(Exception){}}
            Console.WriteLine("PASS a folder changed during a backup is backed up once after it ends");
        }

        // A widget backup larger than the monitor, or placed off it, is fitted into the working area when restored, and the fitted value is saved again.
        static void WidgetBackupBounds(){
            string dir=Temp();
            try{
                var area=Screen.PrimaryScreen.WorkingArea;var store=new StateStore(dir);
                var widget=new CalendarWidget(store,h=>Task.FromResult(0),(id,key)=>{},e=>{});
                widget.RestorePreferences(new WidgetSettings{enabled=false,x=area.Left+100,y=area.Top+120,width=380,height=590});
                Check(widget.Bounds==new Rectangle(area.Left+100,area.Top+120,380,590),"a normal widget backup is restored at its saved size and position");
                widget.RestorePreferences(new WidgetSettings{enabled=false,x=area.Left+50,y=area.Top+50,width=9000,height=9000});
                Check(area.Contains(widget.Bounds),"a widget backup larger than the monitor is fitted inside the working area");
                widget.RestorePreferences(new WidgetSettings{enabled=false,x=area.Right+5000,y=area.Bottom+5000,width=380,height=590});
                Check(area.Contains(widget.Bounds)&&widget.Bounds.Size==new Size(380,590),"a widget backup placed off the monitor is moved back inside the working area");
                var saved=Codec.Read<WidgetSettings>(File.ReadAllText(Path.Combine(dir,"widget.json")));
                Check(new Rectangle(saved.x,saved.y,saved.width,saved.height)==widget.Bounds,"the fitted widget position and size are saved again");
                widget.Dispose();
                var shortArea=new Rectangle(0,0,1280,400);var fitted=CalendarWidget.FitToArea(new WidgetSettings{width=380,height=590},shortArea,900,300);
                Check(shortArea.Contains(fitted),"a widget backup on a monitor shorter than the widget minimum stays inside the working area");
            }finally{try{Directory.Delete(dir,true);}catch(Exception){}}
            Console.WriteLine("PASS widget backups are fitted to the working area on restore");
        }

        // Touchpads send deltas under one notch: small turns add up like one full notch, and turning back cancels them.
        static void WheelSteps(){
            var flags=BindingFlags.Instance|BindingFlags.Public|BindingFlags.NonPublic;
            var agendaWheel=typeof(WidgetAgenda).GetMethod("Wheel",flags);
            Func<int,WidgetAgenda> agenda=delta=>{var a=new WidgetAgenda();a.Scrollbar.SetMetrics(1000,200);agendaWheel.Invoke(a,new object[]{a,new MouseEventArgs(MouseButtons.None,0,0,0,delta)});return a;};
            var one=agenda(-120);var halves=agenda(-60);agendaWheel.Invoke(halves,new object[]{halves,new MouseEventArgs(MouseButtons.None,0,0,0,-60)});
            Check(one.Scrollbar.GlideTarget>0&&halves.Scrollbar.GlideTarget==one.Scrollbar.GlideTarget,"two -60 wheel turns in the agenda scroll as far as one -120 turn");
            var back=agenda(-120);double down=back.Scrollbar.GlideTarget;
            agendaWheel.Invoke(back,new object[]{back,new MouseEventArgs(MouseButtons.None,0,0,0,60)});
            Check(back.Scrollbar.GlideTarget==down,"one +60 turn does not yet undo a -120 turn");
            agendaWheel.Invoke(back,new object[]{back,new MouseEventArgs(MouseButtons.None,0,0,0,60)});
            Check(back.Scrollbar.GlideTarget==0,"two +60 turns cancel the earlier -120 turn in the agenda");
            var bar=new ThemeScrollBar();bar.SetMetrics(1000,200);
            var barWheel=typeof(ThemeScrollBar).GetMethod("OnMouseWheel",flags);
            barWheel.Invoke(bar,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-60)});barWheel.Invoke(bar,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-60)});
            var barOne=new ThemeScrollBar();barOne.SetMetrics(1000,200);barWheel.Invoke(barOne,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-120)});
            Check(bar.GlideTarget>0&&bar.GlideTarget==barOne.GlideTarget,"two -60 wheel turns on the scrollbar scroll as far as one -120 turn");
            Console.WriteLine("PASS small wheel turns add up in the agenda and the scrollbar");
        }

        static void PopupWheels(){
            // Time and select popups: 120-unit turns and small touchpad deltas scroll the list, never the chosen value.
            var flags=BindingFlags.Instance|BindingFlags.Public|BindingFlags.NonPublic;
            Func<TimePicker> time=()=>new TimePicker(new TimeField()){Size=new Size(196,236)};
            Func<TimePicker,int[]> offsets=p=>(int[])typeof(TimePicker).GetField("offsets",flags).GetValue(p);
            Func<TimePicker,int,Point> hourAt=(p,row)=>{float s=p.DeviceDpi/96f;return new Point(p.Width/2,(int)(8*s)+(int)Math.Round(28*s)*row+1);};
            var timeWheel=typeof(TimePicker).GetMethod("WheelAt",flags);
            var hourHalves=time();Action<TimePicker,int> wheel=(p,delta)=>timeWheel.Invoke(p,new object[]{hourAt(p,3),delta});
            wheel(hourHalves,-60);
            Check(offsets(hourHalves)[1]==0,"one -60 turn in the time picker waits for a full notch");
            wheel(hourHalves,-60);
            var hourOne=time();wheel(hourOne,-120);
            Check(offsets(hourOne)[1]>0&&offsets(hourHalves)[1]==offsets(hourOne)[1],"two -60 turns in the time picker scroll as far as one -120 turn");
            string picked=null;var done=time();done.Done=v=>picked=v;
            wheel(done,-60);wheel(done,-60);
            Check(offsets(done)[1]>0,"two -60 wheel turns scroll the hour column of the time picker");
            var keyDown=typeof(TimePicker).GetMethod("OnKeyDown",flags);
            keyDown.Invoke(done,new object[]{new KeyEventArgs(Keys.Enter)});
            Check(picked=="09:00","small wheel turns in the time picker leave the chosen time unchanged");
            var top=time();wheel(top,120);
            Check(offsets(top)[1]==0,"wheel turns above the first hour stay at the top of the time picker");
            var bottomFar=time();var bottomNear=time();
            for(int i=0;i<100;i++)wheel(bottomFar,-120);for(int i=0;i<40;i++)wheel(bottomNear,-120);
            Check(offsets(bottomFar)[1]>0&&offsets(bottomFar)[1]==offsets(bottomNear)[1],"wheel turns past the last hour stop at the end of the time picker");

            var select=new SelectField();for(int i=0;i<12;i++)select.Add("k"+i,"항목 "+i);
            var listType=typeof(SelectField).GetNestedType("OptionList",BindingFlags.NonPublic);
            string pickedOption=null;
            Func<string> keyOf=()=>select.Value;
            Func<object> list=()=>{var o=Activator.CreateInstance(listType,flags,null,new object[]{select},null);((Control)o).Size=new Size(200,120);listType.GetField("Picked",flags).SetValue(o,(Action<string>)(k=>pickedOption=k));return o;};
            var listWheel=listType.GetMethod("OnMouseWheel",flags);
            Func<object,int> listOffset=o=>(int)listType.GetField("offset",flags).GetValue(o);
            var halves=list();listWheel.Invoke(halves,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-60)});
            Check(listOffset(halves)==0,"one -60 turn in the select popup waits for a full notch");
            listWheel.Invoke(halves,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-60)});
            var whole=list();listWheel.Invoke(whole,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-120)});
            Check(listOffset(whole)>0&&listOffset(halves)==listOffset(whole),"two -60 turns in the select popup scroll as far as one -120 turn");
            var up=list();listWheel.Invoke(up,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,120)});
            Check(listOffset(up)==0,"wheel turns above the first option stay at the top of the select popup");
            var end=list();for(int i=0;i<100;i++)listWheel.Invoke(end,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-60)});
            var endFew=list();for(int i=0;i<50;i++)listWheel.Invoke(endFew,new object[]{new MouseEventArgs(MouseButtons.None,0,0,0,-60)});
            Check(listOffset(end)==listOffset(endFew)&&listOffset(end)>0,"wheel turns past the last option stop at the end of the select popup");
            Check(keyOf()=="k0"&&pickedOption==null,"wheel turns in the select popup neither change nor pick the selected option");
            Console.WriteLine("PASS small wheel turns scroll the time and select popups without changing the selection");
        }

        static void KeyboardTimePicker(){
            // Arrow keys move through the ampm/hour/minute columns and step the value; Enter confirms, Esc closes with null.
            var flags=BindingFlags.Instance|BindingFlags.Public|BindingFlags.NonPublic;
            var keyDown=typeof(TimePicker).GetMethod("OnKeyDown",flags);
            var column=typeof(TimePicker).GetMethod("Column",flags);
            var offsets=typeof(TimePicker).GetField("offsets",flags);
            Func<Keys[],string> run=keys=>{
                string picked="unset";var p=new TimePicker(new TimeField()){Size=new Size(196,236)};p.Done=v=>picked=v;
                foreach(var k in keys)keyDown.Invoke(p,new object[]{new KeyEventArgs(k)});
                return picked;
            };
            Check(run(new[]{Keys.Down,Keys.Enter})=="10:00","Up/Down in the hour column move the time picker value and Enter confirms it");
            Check(run(new[]{Keys.Up,Keys.Enter})=="08:00","Up in the hour column moves to the previous hour");
            Check(run(new[]{Keys.Left,Keys.Down,Keys.Enter})=="21:00","Left moves to the ampm column and Down switches to 오후");
            Check(run(new[]{Keys.Right,Keys.Right,Keys.Down,Keys.Enter})=="09:01","Right moves to the minute column and Down steps the minute");
            Check(run(new[]{Keys.Left,Keys.Up,Keys.Enter})=="09:00","Up at the first ampm stop does not wrap");
            Check(run(new[]{Keys.Right,Keys.Up,Keys.Enter})=="09:00","Up at the first minute stop does not wrap");
            Check(run(new[]{Keys.Right,Keys.Right,Keys.Right,Keys.Enter})=="09:00","Right stops at the minute column");
            Check(run(new[]{Keys.Down,Keys.Escape})==null,"Esc closes the time picker without changing the field");
            Check(run(new[]{Keys.Right,Keys.Right})=="unset","arrow keys alone do not confirm the time picker");

            var far=new TimePicker(new TimeField()){Size=new Size(196,236)};
            keyDown.Invoke(far,new object[]{new KeyEventArgs(Keys.Right)});
            for(int i=0;i<59;i++)keyDown.Invoke(far,new object[]{new KeyEventArgs(Keys.Down)});
            int top=59*(int)Math.Round(28*(far.DeviceDpi/96f));
            var minuteArea=(Rectangle)column.Invoke(far,new object[]{2});
            Check(((int[])offsets.GetValue(far))[2]+minuteArea.Height>=top+(int)Math.Round(28*(far.DeviceDpi/96f)),"the keyboard-selected minute 59 scrolls into view in the time picker");
            Console.WriteLine("PASS keyboard moves the time picker selection and Esc closes it");
        }

        static void Ics(){
            // R5: weekly COUNT=4000 needs 76 years; the last date is exact, not cut at a horizon.
            var r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260101\r\nRRULE:FREQ=WEEKLY;COUNT=4000\r\nSUMMARY:긴 반복\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            var e=r.Events.Single();
            Check(e.repeat=="weekly"&&e.repeatUntil==Rules.AddDays("2026-01-01",7*3999)&&r.Simplified==0,"weekly COUNT=4000 keeps all 4000 dates (until "+e.repeatUntil+")");
            Check(Rules.Occurrences(new[]{e},e.startDate,e.repeatUntil,false).Count==4000,"the imported series has exactly 4000 dates");
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260101\r\nRRULE:FREQ=DAILY;COUNT=500000\r\nSUMMARY:너무 긴 반복\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            Check(r.Events.Single().repeat=="none"&&r.Simplified==1,"a COUNT the app cannot hold is reported, not silently cut");
            // A COUNT that is zero, negative or not a number must not become an endless weekly series.
            foreach(var bad in new[]{"0","-3","abc",""}){
                r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260101\r\nRRULE:FREQ=WEEKLY;COUNT="+bad+"\r\nSUMMARY:잘못된 COUNT\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
                e=r.Events.Single();
                Check(e.repeat=="none"&&e.repeatUntil==""&&r.Simplified==1,"COUNT='"+bad+"' is reported as simplified, not an endless repeat");
            }
            // BYMONTHDAY=31 from Jan 31 skips February and April; the app's monthly would clamp to Feb 28, so the rule is kept as its first date.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260131\r\nRRULE:FREQ=MONTHLY;BYMONTHDAY=31;COUNT=3\r\nSUMMARY:말일 반복\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            e=r.Events.Single();
            Check(e.repeat=="none"&&e.startDate=="2026-01-31"&&r.Simplified==1,"BYMONTHDAY=31 is not widened into a clamped monthly series");
            var first=Rules.Occurrences(new[]{e},"2026-01-01","2026-12-31",false).Select(o=>o.startDate).ToList();
            Check(first.Count==1&&first[0]=="2026-01-31","BYMONTHDAY=31 keeps only the first date, not Feb 28 or Mar 31");
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260131\r\nRRULE:FREQ=MONTHLY;COUNT=3\r\nSUMMARY:말일 반복2\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            Check(r.Events.Single().repeat=="none"&&r.Simplified==1,"a 31st monthly rule without BYMONTHDAY is not clamped either");
            // Days 1-28 are unchanged: COUNT=3 from Jan 15 ends on Mar 15.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260115\r\nRRULE:FREQ=MONTHLY;BYMONTHDAY=15;COUNT=3\r\nSUMMARY:15일 반복\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            e=r.Events.Single();
            Check(e.repeat=="monthly"&&e.repeatUntil=="2026-03-15"&&r.Simplified==0,"monthly BYMONTHDAY=15 COUNT=3 still ends on 2026-03-15 (until "+e.repeatUntil+")");
            // A timed UNTIL is an instant: 18:00 daily ending at 17:00 on Jan 5 must not keep a Jan 5 occurrence.
            Func<string,string> untilOf=rule=>{
                r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260101T180000\r\nRRULE:FREQ=DAILY;"+rule+"\r\nSUMMARY:시각 UNTIL\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
                return r.Events.Single().repeatUntil;};
            Check(untilOf("UNTIL=20260105T170000")=="2026-01-04","UNTIL 17:00 on Jan 5 excludes the 18:00 occurrence on Jan 5 (until "+untilOf("UNTIL=20260105T170000")+")");
            Check(untilOf("UNTIL=20260105T180000")=="2026-01-05","UNTIL equal to the start time keeps the Jan 5 occurrence");
            Check(untilOf("UNTIL=20260105T190000")=="2026-01-05","UNTIL after the start time keeps the Jan 5 occurrence");
            Check(untilOf("UNTIL=20260105")=="2026-01-05","a date-only UNTIL on a timed series keeps its date");
            Check(untilOf("UNTIL=20260101T170000")=="2026-01-01","UNTIL on the start date is unchanged by the time rule");
            var untilUtc=new DateTime(2026,1,5,17,0,0).ToUniversalTime().ToString("yyyyMMdd'T'HHmmss'Z'",System.Globalization.CultureInfo.InvariantCulture);
            Check(untilOf("UNTIL="+untilUtc)=="2026-01-04","a UTC UNTIL is compared in local time (UNTIL="+untilUtc+")");
            // An all-day series keeps its date-only UNTIL behaviour even when UNTIL carries a time.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260101\r\nRRULE:FREQ=DAILY;UNTIL=20260105T170000\r\nSUMMARY:종일 UNTIL\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            Check(r.Events.Single().repeatUntil=="2026-01-05","an all-day series keeps the UNTIL date");
            // A DURATION too large for the app's dates skips only its own VEVENT; the normal event in the same file is still imported and counted.
            foreach(var bad in new[]{"P2147483648D","P99999999999999999999999999D","PT2562047788H","P1000000000W"}){
                r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260101T100000\r\nDURATION:"+bad+"\r\nSUMMARY:범위 밖\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
                Check(r.Events.Count==0&&r.Skipped==1,"DURATION="+bad+" skips its VEVENT and counts it as skipped, without an exception");
            }
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260101T100000\r\nDURATION:P2147483648D\r\nSUMMARY:범위 밖\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:20260102T100000\r\nDURATION:PT1H\r\nSUMMARY:정상\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            Check(r.Events.Count==1&&r.Events[0].title=="정상"&&r.Skipped==1,"a bad DURATION does not stop the normal VEVENT after it from being imported");
            // A normal DURATION still gives the end: PT1H from 10:00 ends at 11:00, and P1W on an all-day start covers 7 days.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260101T100000\r\nDURATION:PT1H\r\nSUMMARY:한 시간\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            e=r.Events.Single();
            Check(e.endDate=="2026-01-01"&&e.endTime=="11:00"&&r.Skipped==0,"DURATION PT1H from 10:00 ends at 11:00 (end "+e.endDate+" "+e.endTime+")");
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260101\r\nDURATION:P1W\r\nSUMMARY:일주일\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            e=r.Events.Single();
            Check(e.startDate=="2026-01-01"&&e.endDate=="2026-01-07"&&r.Skipped==0,"DURATION P1W on an all-day start ends on 2026-01-07 (end "+e.endDate+")");
            // A file whose only VEVENT is skipped imports nothing, but the notice says a VEVENT was skipped, not that none was found.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260101T100000\r\nDURATION:P2147483648D\r\nSUMMARY:범위 밖\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            Check(r.Events.Count==0&&r.Skipped==1&&r.FoundVEvent,"a file with only a skipped VEVENT still reports that a VEVENT was found");
            string noticeTitle,noticeDetail;
            IcsImport.NothingToImport(r,0,out noticeTitle,out noticeDetail);
            Check(noticeTitle=="가져올 일정이 없어요"&&noticeDetail.Contains("가져오지 못한 일정 1개는 건너뛰었어요")&&!noticeDetail.Contains("찾지 못했어요"),"a skipped-only file notice counts the skipped VEVENT (detail: "+noticeDetail+")");
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n","work",null);
            IcsImport.NothingToImport(r,0,out noticeTitle,out noticeDetail);
            Check(!r.FoundVEvent&&noticeDetail=="파일에서 일정(VEVENT)을 찾지 못했어요.","a file without any VEVENT still says none was found");
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260101T100000\r\nSTATUS:CANCELLED\r\nSUMMARY:취소\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            IcsImport.NothingToImport(r,0,out noticeTitle,out noticeDetail);
            Check(r.Cancelled==1&&noticeDetail.Contains("취소된 일정 1개")&&!noticeDetail.Contains("찾지 못했어요"),"a cancelled-only file notice counts the cancelled VEVENT");
            IcsImport.NothingToImport(r,2,out noticeTitle,out noticeDetail);
            Check(noticeDetail.Contains("같은 일정 2개를 건너뛰었어요."),"duplicates are still counted in the notice");
        }

        static void IcsDuplicates(){
            // Same title and start time, but another end, or a repeat: three different schedules, all imported.
            const string text="BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T110000\r\nSUMMARY:병원\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T120000\r\nSUMMARY:병원\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T110000\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:병원\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
            var parsed=IcsImport.Parse(text,"work",null);
            int duplicates;var fresh=IcsImport.FreshEvents(new CalendarEvent[0],parsed.Events,out duplicates);
            Check(parsed.Events.Count==3&&fresh.Count==3&&duplicates==0,"same title and start with another end or repeat are all imported");
            // The stored copies go through the same JSON as a save; importing the same text again then adds nothing.
            var stored=fresh.Select(x=>Codec.Read<CalendarEvent>(Codec.Json(x))).ToArray();
            var again=IcsImport.Parse(text,"work",null);
            var none=IcsImport.FreshEvents(stored,again.Events,out duplicates);
            Check(none.Count==0&&duplicates==3,"importing the same iCalendar file again adds nothing");
            // A changed skipped date makes a different series, so it is imported next to the stored one.
            var changed=IcsImport.Parse(text.Replace("RRULE:FREQ=WEEKLY","RRULE:FREQ=WEEKLY\r\nEXDATE:20260308T100000"),"work",null);
            var added=IcsImport.FreshEvents(stored,changed.Events,out duplicates);
            Check(added.Count==1&&duplicates==2&&added[0].repeat=="weekly","a repeat with other skipped dates is imported, the rest are still recognized");
        }

        static void IcsRepeatDates(){
            // RDATE adds dates to a repeat: each extra date is a schedule with the series' title, memo, time, span and reminder.
            const string weekly="BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T110000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nRDATE:20260322T100000\r\nSUMMARY:치과\r\nDESCRIPTION:세척 예약\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
            var r=IcsImport.Parse(weekly,"work",10);
            var series=r.Events.Where(x=>x.repeat=="weekly").ToList();var extras=r.Events.Where(x=>x.repeat=="none").ToList();
            Check(series.Count==1&&series[0].repeatUntil==Rules.AddDays("2026-03-01",14)&&extras.Count==1,"an RRULE with an RDATE keeps the repeat and adds the extra date as its own schedule");
            var x0=extras[0];
            Check(x0.startDate=="2026-03-22"&&x0.endDate=="2026-03-22"&&x0.startTime=="10:00"&&x0.endTime=="11:00","the RDATE occurrence keeps the series' time (start "+x0.startDate+" "+x0.startTime+")");
            Check(x0.title=="치과"&&x0.note=="세척 예약"&&x0.reminder==10&&x0.id!=series[0].id&&x0.excludedDates.Length==0,"the RDATE occurrence keeps the title, memo and reminder under a new id");
            // A multi-day all-day series keeps its span on an RDATE date.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20260301\r\nDTEND;VALUE=DATE:20260303\r\nRDATE;VALUE=DATE:20260320\r\nSUMMARY:출장\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            Check(r.Events.Count==2&&r.Events[1].startDate=="2026-03-20"&&r.Events[1].endDate=="2026-03-21"&&r.Events[1].startTime==""&&r.Events[1].repeat=="none","an all-day RDATE without RRULE keeps the two-day span and adds the date");
            // A date-time PERIOD counts by its start; a date-time RDATE on another minute is another occurrence.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T110000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nRDATE;VALUE=PERIOD:20260322T140000/PT2H\r\nRDATE:20260308T150000\r\nSUMMARY:병원\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            var starts=r.Events.Where(x=>x.repeat=="none").Select(x=>x.startDate+" "+x.startTime).OrderBy(x=>x,StringComparer.Ordinal).ToArray();
            Check(starts.SequenceEqual(new[]{"2026-03-08 15:00","2026-03-22 14:00"}),"a PERIOD RDATE counts by its start and a same-day RDATE at another time is another occurrence ("+string.Join(", ",starts)+")");
            // A PERIOD keeps its own end, from a duration or an explicit end time, and does not take the series' 10:00-11:00.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T110000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nRDATE;VALUE=PERIOD:20260322T140000/PT2H\r\nSUMMARY:병원\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            var byDuration=r.Events.Where(x=>x.repeat=="none").ToList();
            Check(byDuration.Count==1&&byDuration[0].startDate=="2026-03-22"&&byDuration[0].startTime=="14:00"&&byDuration[0].endDate=="2026-03-22"&&byDuration[0].endTime=="16:00","a PERIOD RDATE with a duration keeps its own end (14:00-16:00)");
            Check(r.Events[0].startTime=="10:00"&&r.Events[0].endTime=="11:00","the series keeps its own 10:00-11:00 when an RDATE has a PERIOD");
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T110000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nRDATE;VALUE=PERIOD:20260322T140000/20260322T153000,20260315T220000/PT3H\r\nSUMMARY:병원\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            var explicitEnd=r.Events.Where(x=>x.repeat=="none").OrderBy(x=>x.startDate,StringComparer.Ordinal).ToList();
            Check(explicitEnd.Count==2&&explicitEnd[1].endDate=="2026-03-22"&&explicitEnd[1].endTime=="15:30","a PERIOD RDATE with an explicit end time keeps that end (14:00-15:30)");
            Check(explicitEnd[0].startTime=="22:00"&&explicitEnd[0].endDate=="2026-03-16"&&explicitEnd[0].endTime=="01:00","a PERIOD RDATE running past midnight ends on the next day (22:00-01:00)");
            // The series' own date (DTSTART), an RRULE date, a repeated RDATE and an EXDATE-skipped RDATE are not added twice or at all.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T110000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nEXDATE:20260315T100000\r\nRDATE:20260301T100000,20260308T100000,20260315T100000,20260322T100000,20260322T100000\r\nSUMMARY:병원\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            var extra=r.Events.Where(x=>x.repeat=="none").ToList();
            Check(extra.Count==1&&extra[0].startDate=="2026-03-22","an RDATE that repeats the start, an RRULE date or an EXDATE is not added again (extras: "+extra.Count+")");
            Check(r.Events.Count==2&&r.Events[0].excludedDates.SequenceEqual(new[]{"2026-03-15"}),"the series keeps its EXDATE and the RDATE extra is the only added occurrence");
            // DTSTART with seconds is saved to the minute, so an RDATE on an RRULE date at the same minute is not a second occurrence.
            r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100030\r\nDTEND:20260301T110000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nRDATE:20260308T100000,20260322T100045\r\nSUMMARY:병원\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            var secondsExtra=r.Events.Where(x=>x.repeat=="none").Select(x=>x.startDate+" "+x.startTime).ToArray();
            Check(secondsExtra.SequenceEqual(new[]{"2026-03-22 10:00"}),"an RDATE on an RRULE date at the same minute as a DTSTART with seconds is not added twice (extras: "+string.Join(", ",secondsExtra)+")");
            // Without RRULE, DTSTART plus RDATE is one schedule per date, and importing the file again adds nothing.
            const string plain="BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260301T100000\r\nDTEND:20260301T110000\r\nRDATE:20260305T100000,20260310T100000\r\nSUMMARY:회의\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
            r=IcsImport.Parse(plain,"work",null);
            Check(r.Events.Count==3&&r.Events.All(x=>x.repeat=="none"),"DTSTART plus two RDATE dates imports three one-off schedules");
            var stored=r.Events.Select(x=>Codec.Read<CalendarEvent>(Codec.Json(x))).ToArray();
            int duplicates;var fresh=IcsImport.FreshEvents(stored,IcsImport.Parse(plain,"work",null).Events,out duplicates);
            Check(fresh.Count==0&&duplicates==3,"importing a file with RDATE dates again adds nothing");
        }

        static void LeapDayIcs(){
            // A yearly series from Feb 29 exports so that common years keep Feb 28 and leap years keep Feb 29, once each,
            // and it comes back as a yearly series with the same dates. Timed starts are checked too: 00:30 falls on another UTC day in some zones.
            foreach(var e in new[]{Event("leap-all","2024-02-29","yearly"),Event("leap-timed","2024-02-29","yearly",time:"00:30")}){
                var text=IcsExport.Write(new[]{e},c=>"");
                Check(text.Contains("RRULE:FREQ=YEARLY;BYMONTH=")&&!text.Contains("RRULE:FREQ=YEARLY\r\n"),"a Feb 29 yearly series exports a rule that keeps common years, not a plain FREQ=YEARLY ("+e.id+")");
                if(e.startTime=="")Check(text.Contains("RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1\r\n"),"an all-day Feb 29 yearly series exports to the last day of February");
                var back=IcsImport.Parse(text,"work",null);
                var imported=back.Events.Single();
                var expected=Rules.Occurrences(new[]{e},"2024-01-01","2030-12-31",false).Select(o=>o.startDate).ToList();
                var actual=Rules.Occurrences(new[]{imported},"2024-01-01","2030-12-31",false).Select(o=>o.startDate).ToList();
                Check(expected.Contains("2025-02-28")&&expected.Contains("2028-02-29")&&expected.Count==7,"the app's Feb 29 yearly series has Feb 28 in common years and Feb 29 in leap years");
                Check(imported.repeat=="yearly"&&back.Simplified==0,"an exported Feb 29 yearly series is imported as a repeat, not simplified ("+e.id+")");
                Check(actual.SequenceEqual(expected),"the exported Feb 29 yearly series keeps the app's dates after re-import ("+e.id+")");
                Check(imported.startDate==e.startDate&&imported.startTime==e.startTime,"the exported Feb 29 yearly series keeps its start date and time ("+e.id+")");
            }
            // A shifted leap-day rule only matches the start whose UTC shift it was written for: other rules are simplified, not widened.
            foreach(var rule in new[]{"FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-2","FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=1"}){
                var r=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20240229\r\nRRULE:"+rule+"\r\nSUMMARY:외부 윤년 규칙\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
                Check(r.Events.Single().repeat=="none"&&r.Simplified==1,"an all-day Feb 29 start with "+rule+" is simplified, not a yearly repeat");
            }
            var local=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20240229T120000\r\nRRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-2\r\nSUMMARY:외부 윤년 시각 규칙\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            Check(local.Events.Single().repeat=="none"&&local.Simplified==1,"a noon Feb 29 start with BYMONTHDAY=-2 (another UTC shift) is simplified");
            local=IcsImport.Parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20240229T120000\r\nRRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1\r\nSUMMARY:외부 윤년 시각 규칙2\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n","work",null);
            Check(local.Events.Single().repeat=="yearly"&&local.Simplified==0,"a noon Feb 29 start with BYMONTHDAY=-1 keeps its yearly repeat");
        }

        static T Field<T>(object target,string name){return (T)target.GetType().GetField(name,BindingFlags.NonPublic|BindingFlags.Instance).GetValue(target);}
        // Runs the message loop (so the note's timers fire) until the condition holds or the time runs out.
        static bool Pump(Func<bool> condition,int milliseconds){var end=DateTime.Now.AddMilliseconds(milliseconds);while(!condition()&&DateTime.Now<end){Application.DoEvents();System.Threading.Thread.Sleep(20);}return condition();}

        // R7: a failed sticky-note save is shown on its window, retried without another edit once the file is free,
        // and a save that fails at exit leaves the last written copy in place, so a restart still shows that text.
        static void StickyNoteSaveRetry(){
            string dir=Temp();string file=Path.Combine(dir,"sticky-notes.json");string pending=Path.Combine(dir,"sticky-notes.pending.json");var errors=new List<Exception>();
            try{
                var notes=new StickyNotes(dir,errors.Add);notes.Create(null);
                var window=Field<Dictionary<string,StickyNoteWindow>>(notes,"windows").Values.Single();var box=Field<TextBox>(window,"text");
                box.Text="첫 줄";
                Check(Pump(()=>File.Exists(file)&&File.ReadAllText(file).Contains("첫 줄"),3000),"a sticky note edit is written to its file");
                using(Lock(file)){
                    box.Text="잠긴 중 쓴 내용";
                    Pump(()=>errors.Count>0&&Field<bool>(window,"unsaved"),3000);
                    Check(errors.Count>0&&Field<bool>(window,"unsaved"),"a failed sticky note save marks its window as not saved");
                    Check(File.Exists(pending)&&File.ReadAllText(pending).Contains("잠긴 중 쓴 내용"),"a failed sticky note save keeps the newest text in the pending copy");
                }
                Check(Pump(()=>!Field<bool>(window,"unsaved")&&File.ReadAllText(file).Contains("잠긴 중 쓴 내용"),10000),"a sticky note is saved again by itself once the file is free, without another edit");
                Check(!File.Exists(pending),"the pending copy is removed once the note is saved to its file");
                using(Lock(file)){
                    box.Text="종료 중 내용";
                    notes.Dispose();
                }
                var kept=Codec.Read<List<StickyNote>>(File.ReadAllText(file));
                Check(kept.Single().text=="잠긴 중 쓴 내용","a failed save at exit keeps the last written text in the file");
                Check(File.Exists(pending)&&File.ReadAllText(pending).Contains("종료 중 내용"),"a failed save at exit keeps the newest edit in the pending copy");
                var again=new StickyNotes(dir,errors.Add);again.Restore();
                var reopened=Field<Dictionary<string,StickyNoteWindow>>(again,"windows").Values.Single();
                Check(Field<TextBox>(reopened,"text").Text=="종료 중 내용","the newest sticky note edit is restored after a restart");
                Check(!File.Exists(pending)&&File.ReadAllText(file).Contains("종료 중 내용"),"the restored note is written back to its file and the pending copy removed");
                again.Dispose();
            }finally{try{Directory.Delete(dir,true);}catch(Exception){}}
        }

        // A sticky note saved on a monitor that is gone (or moved away) opens inside a working area and keeps that place; a note still on screen keeps its place.
        static void StickyNoteBounds(){
            var primary=new Rectangle(0,0,1920,1040);var second=new Rectangle(1920,0,1280,1000);
            var fitted=StickyNotes.FitBounds(new Rectangle(4000,-900,240,220),new[]{primary,second},primary);
            Check(primary.Contains(fitted)&&fitted.Size==new Size(240,220),"a sticky note saved off every monitor is moved into the primary working area at its size");
            var unplugged=StickyNotes.FitBounds(new Rectangle(2500,300,240,220),new[]{primary},primary);
            Check(primary.Contains(unplugged),"a sticky note saved on a monitor that was unplugged is moved onto the primary working area");
            var visible=new Rectangle(2000,300,300,260);Check(StickyNotes.FitBounds(visible,new[]{primary,second},primary)==visible,"a sticky note still visible on the second monitor keeps its place and size");
            var shrunk=StickyNotes.FitBounds(new Rectangle(100,100,2000,1500),new[]{primary},primary);
            Check(shrunk.Size==primary.Size&&primary.Contains(shrunk),"a sticky note larger than the monitor is fitted to its working area");

            string dir=Temp();var errors=new List<Exception>();var area=Screen.PrimaryScreen.WorkingArea;
            try{
                var file=Path.Combine(dir,"sticky-notes.json");
                File.WriteAllText(file,"[{\"id\":\"off\",\"text\":\"off\",\"color\":\"yellow\",\"x\":"+(area.Right+5000)+",\"y\":"+(area.Bottom+5000)+",\"width\":240,\"height\":220,\"closed\":false},"
                    +"{\"id\":\"here\",\"text\":\"here\",\"color\":\"pink\",\"x\":"+(area.Left+100)+",\"y\":"+(area.Top+120)+",\"width\":300,\"height\":260,\"closed\":false}]",new System.Text.UTF8Encoding(false));
                var notes=new StickyNotes(dir,errors.Add);notes.Restore();
                var windows=Field<Dictionary<string,StickyNoteWindow>>(notes,"windows");
                var off=windows["off"].Bounds;var here=windows["here"].Bounds;
                Check(Screen.AllScreens.Any(s=>s.WorkingArea.Contains(off)),"a sticky note saved off the monitor opens fully inside a working area");
                Check(here==new Rectangle(area.Left+100,area.Top+120,300,260),"a sticky note still on the monitor opens at its saved place");
                notes.Dispose();
                var saved=Codec.Read<List<StickyNote>>(File.ReadAllText(file));
                var kept=saved.Single(n=>n.id=="off");
                Check(new Rectangle(kept.x,kept.y,kept.width,kept.height)==off,"the corrected place of an off-screen sticky note is saved for the next start");
                var moved=saved.Single(n=>n.id=="here");Check(moved.x==area.Left+100&&moved.y==area.Top+120,"a sticky note kept on screen is saved at the same place");
            }finally{try{Directory.Delete(dir,true);}catch(Exception){}}
            Console.WriteLine("PASS sticky notes are opened inside a working area");
        }

        // A reminder that came due while the app was closed is shown once after a restart; one older than 24 hours is not.
        static void AlarmCatchUp(){
            string dir=Temp();var store=new StateStore(dir);var now=DateTime.Now;
            var state=CalendarView.Clone(store.Snapshot);
            state.events=new[]{Event("recent",Rules.Key(now.AddMinutes(-10)),reminder:0,time:now.AddMinutes(-10).ToString("HH:mm")),Event("stale",Rules.Key(now.AddHours(-25)),reminder:0,time:now.AddHours(-25).ToString("HH:mm"))};
            store.Save(Codec.Json(state),h=>Task.FromResult(0)).GetAwaiter().GetResult();
            var delivered=new List<string>();Action<List<Alarm>,bool,bool> record=(list,fresh,silent)=>{if(fresh)delivered.AddRange(list.Select(a=>a.eventId));};
            using(var alarms=new AlarmService(store)){alarms.Delivered+=record;alarms.CheckAt(DateTime.UtcNow);}
            Check(delivered.SequenceEqual(new[]{"recent"}),"a reminder missed while the app was closed is shown once after restart, and one older than 24 hours is not ("+string.Join(",",delivered)+")");
            using(var alarms=new AlarmService(store)){alarms.Delivered+=record;alarms.CheckAt(DateTime.UtcNow);}
            Check(delivered.Count==1,"a reminder already recorded in the ledger is not shown again after another restart");
            try{Directory.Delete(dir,true);}catch(Exception){}
        }
        static async Task Saves(){
            string dir=Temp();var store=new StateStore(dir);var failures=new List<Exception>();store.ListenerFailed+=failures.Add;
            string tomorrow=Rules.Key(DateTime.Today.AddDays(1));
            var state=CalendarView.Clone(store.Snapshot);state.events=new[]{Event("a",tomorrow,reminder:10,time:"10:00"),Event("b",tomorrow,reminder:10,time:"11:00")};
            await store.Save(Codec.Json(state),h=>Task.FromResult(0));
            using(var alarms=new AlarmService(store)){
                var delivered=new List<string>();alarms.Delivered+=(list,fresh,silent)=>{if(fresh)delivered.AddRange(list.Select(a=>a.eventId));};
                var errors=new List<Exception>();alarms.Error+=errors.Add;
                string ledger=Path.Combine(dir,"notifications.json");
                // First alarm, ledger writable.
                alarms.CheckAt(DateTime.Today.AddDays(1).AddHours(9).AddMinutes(51).ToUniversalTime());
                Check(delivered.Count(id=>id=="a")==1&&File.Exists(ledger),"first reminder delivered and recorded");
                // R3: the next alarm comes while the ledger is locked: still delivered, written once unlocked.
                using(Lock(ledger)){
                    alarms.CheckAt(DateTime.Today.AddDays(1).AddHours(10).AddMinutes(51).ToUniversalTime());
                    Check(delivered.Count(id=>id=="b")==1,"reminder is delivered while its ledger file is locked");
                    Check(errors.Count>0,"the failed ledger write is reported to the log");
                }
                alarms.CheckAt(DateTime.Today.AddDays(1).AddHours(10).AddMinutes(53).ToUniversalTime());
                Check(delivered.Count(id=>id=="b")==1,"a locked-then-freed ledger does not deliver the reminder twice");
                Check(File.ReadAllText(ledger).Contains(tomorrow)&&Codec.Read<AlarmLedger>(File.ReadAllText(ledger)).sent.Keys.Count(k=>k.StartsWith("b@"))==1,"the ledger is written once the file is free again");
                // R1: deleting a schedule with an unread alert while the ledger is locked is still a successful save.
                var next=CalendarView.Clone(store.Snapshot);next.events=next.events.Where(x=>x.id!="a").ToArray();
                CalendarState saved=null;Exception thrown=null;
                using(Lock(ledger)){try{saved=await store.Save(Codec.Json(next),h=>Task.FromResult(0));}catch(Exception error){thrown=error;}}
                Check(thrown==null&&saved!=null,"a committed save is reported as saved even when the alarm ledger is locked"+(thrown!=null?" ("+thrown.Message+")":""));
                var onDisk=Rules.Validate(File.ReadAllText(Path.Combine(dir,"calendar.json")));
                Check(onDisk.revision==saved.revision&&onDisk.events.All(x=>x.id!="a")&&store.Snapshot.revision==saved.revision,"response, memory and file agree after the save");
            }
            // A listener that throws is logged through ListenerFailed, not turned into a failed save.
            Action boom=()=>{throw new IOException("listener failed");};store.Changed+=boom;
            var again=CalendarView.Clone(store.Snapshot);again.tasks=new[]{new CalendarTask{id="t",title="할 일",dueDate="",createdAt="2026-11-15T00:00:00.000Z",done=false}};
            var result=await store.Save(Codec.Json(again),h=>Task.FromResult(0));store.Changed-=boom;
            Check(result.tasks.Length==1&&failures.Any(f=>f.Message=="listener failed"),"a throwing Changed listener is logged and the save still succeeds");
            try{Directory.Delete(dir,true);}catch(Exception){}
        }
    }
}
