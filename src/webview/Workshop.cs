using System;
using System.IO;
using System.Windows.Forms;
using System.Threading.Tasks;
using System.Text.RegularExpressions;
using Microsoft.Web.WebView2.WinForms;
using Microsoft.Web.WebView2.Core;

class WorkshopView : Form {
    readonly WebView2 web = new WebView2();
    readonly Label status = new Label { Dock=DockStyle.Top, Height=32, TextAlign=System.Drawing.ContentAlignment.MiddleLeft };
    readonly Timer timeout = new Timer();
    string id, destination, initial;
    bool interactive, downloading, finished;
    int pages;
    static bool Allowed(string address) {
        Uri u;
        return Uri.TryCreate(address,UriKind.Absolute,out u) && u.Scheme=="https" &&
            (u.Host=="vsthemes.org" || u.Host.EndsWith(".vsthemes.org") || u.Host=="codeload.github.com");
    }
    void Finish(int code,string message) {
        if(finished)return;
        status.Text=message;
        if(interactive && code==2)return;
        finished=true; Environment.ExitCode=code;
        Console.WriteLine(message);
        BeginInvoke(new Action(Close));
    }
    async void Start(object sender,EventArgs args){
        try {
            var env=await CoreWebView2Environment.CreateAsync(null,Path.Combine(Application.LocalUserAppDataPath,"WorkshopBrowser"));
            await web.EnsureCoreWebView2Async(env);
            var core=web.CoreWebView2;
            core.Settings.AreHostObjectsAllowed=false;
            core.Settings.IsWebMessageEnabled=false;
            core.NewWindowRequested+=(s,e)=>{e.Handled=true;if(Allowed(e.Uri))core.Navigate(e.Uri);};
            core.PermissionRequested+=(s,e)=>e.State=CoreWebView2PermissionState.Deny;
            core.NavigationStarting+=(s,e)=>{if(!Allowed(e.Uri))e.Cancel=true;};
            core.DownloadStarting+=(s,e)=>{
                var op=e.DownloadOperation;
                if(downloading || !Allowed(op.Uri) || op.TotalBytesToReceive>209715200 ||
                   (!op.Uri.StartsWith("https://codeload.github.com/") && !e.ResultFilePath.EndsWith(".zip",StringComparison.OrdinalIgnoreCase))){
                    e.Cancel=true; return;
                }
                downloading=true;timeout.Stop();timeout.Interval=150000;timeout.Start();
                e.ResultFilePath=destination;e.Handled=true;
                op.BytesReceivedChanged+=(x,y)=>{
                    if(op.BytesReceived>209715200)op.Cancel();
                    status.Text="Загрузка "+id+" · "+(op.BytesReceived/1048576)+" МБ";
                };
                op.StateChanged+=(x,y)=>{
                    if(op.State==CoreWebView2DownloadState.Completed)Finish(0,"ZIP");
                    if(op.State==CoreWebView2DownloadState.Interrupted)Finish(3,op.InterruptReason.ToString());
                };
            };
            core.NavigationCompleted+=async(s,e)=>{
                try {
                    await Task.Delay(650);
                    if(finished || downloading)return;
                    if(!e.IsSuccess){Finish(2,"WebView2: "+e.WebErrorStatus);return;}
                    if(++pages>5){Finish(2,"Не найден ZIP с указанным ID");return;}
                    var js=@"(()=>{const id='IDHERE',a=[...document.links].filter(x=>x.hostname==='vsthemes.org'||x.hostname.endsWith('.vsthemes.org'));
                    const exact=x=>(x.href+' '+x.innerText).includes(id);
                    const match=a.some(x=>exact(x)&&x.href.includes('steamcommunity'))||document.body.innerText.includes(id)||[...document.links].some(x=>x.href.includes('filedetails/?id='+id));
                    const dl=a.find(x=>exact(x)&&/\.zip|download\.php/i.test(x.href))||(match&&a.find(x=>/\/engine\/download\.php|\.zip($|\?)/i.test(x.href)));
                    const article=a.find(x=>exact(x)&&/\.html$/.test(x.pathname)&&x.href!==location.href);
                    const target=dl||article;if(!target)return false;target.click();return true;})()".Replace("IDHERE",id);
                    var moved=await core.ExecuteScriptAsync(js);
                    if(moved!="true"&&!downloading)Finish(2,"Совпадение по ID не найдено. Выберите ZIP на странице.");
                }catch(Exception ex){if(!finished)Finish(4,ex.Message);}
            };
            core.Navigate(initial);
        }catch(Exception ex){Finish(4,ex.Message);}
    }
    [STAThread] static void Main(string[] args){
        Environment.ExitCode=1;
        if(args.Length!=4||!Regex.IsMatch(args[0],"^[0-9]{7,20}$")||!Allowed(args[1]))return;
        Application.EnableVisualStyles();
        var f=new WorkshopView{id=args[0],initial=args[1],destination=args[2],interactive=args[3]=="show",Width=1080,Height=760,Text="Rustpaper · "+args[0]};
        f.status.Text="Поиск по Steam ID "+f.id+" · После загрузки ZIP программа сверит ID и применит обои.";
        f.web.Dock=DockStyle.Fill;f.Controls.Add(f.web);f.Controls.Add(f.status);
        if(!f.interactive){f.Opacity=0;f.ShowInTaskbar=false;f.WindowState=FormWindowState.Minimized;}
        f.timeout.Interval=f.interactive?300000:22000;
        f.timeout.Tick+=(s,e)=>f.Finish(5,"Таймаут WebView2");f.timeout.Start();
        f.Shown+=f.Start;
        Application.Run(f);
    }
}
