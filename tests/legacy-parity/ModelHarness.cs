using System;
using System.IO;
using System.Linq;
using System.Text;

// The 4.x rules and .ics code behind the --model-test protocol, for comparing with the Rust version.
namespace PetCalendarDesktop {
    static class ModelHarness {
        static object Answer(string line){
            var r=Codec.Object(line);
            switch((string)r["action"]){
                case "validate":return Rules.Validate(Codec.Json(r["state"]));
                case "occurrences":return Rules.Occurrences(Events(r),(string)r["from"],(string)r["to"]);
                case "selected-dday":var e=Events(r).FirstOrDefault(x=>x.pinned);return e==null?null:Rules.DdayOccurrence(e,(string)r["today"]);
                case "dday":return Rules.Dday((string)r["date"],(string)r["today"]);
                case "reminder":return Rules.ReminderAt(Codec.Read<Occurrence>(Codec.Json(r["occurrence"])));
                case "ics-import":var i=IcsImport.Parse((string)r["text"],(string)r["category"],(int?)r["reminder"]);return new{events=i.Events,simplified=i.SimplifiedTitles,skipped=i.Skipped,cancelled=i.Cancelled};
                case "ics-export":return IcsExport.Write(Events(r),c=>c);
            }
            throw new Exception("Unknown model command");
        }
        static CalendarEvent[] Events(System.Collections.Generic.Dictionary<string,object> r){return Codec.Read<CalendarEvent[]>(Codec.Json(r["events"]));}
        static void Main(){
            var input=new StreamReader(Console.OpenStandardInput(),new UTF8Encoding(false));
            var output=new StreamWriter(Console.OpenStandardOutput(),new UTF8Encoding(false)){AutoFlush=true};
            string line;
            while((line=input.ReadLine())!=null){
                try{output.WriteLine(Codec.Json(new{ok=true,result=Answer(line)}));}
                catch(Exception error){output.WriteLine(Codec.Json(new{ok=false,error=error.Message}));}
            }
        }
    }
}
