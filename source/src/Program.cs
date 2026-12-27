using System;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;

[assembly: AssemblyTitle("Yozora")]
[assembly: AssemblyProduct("Yozora")]
[assembly: AssemblyVersion("2.0.0.0")]

namespace Yozora
{
    static class Program
    {
        [STAThread]
        static void Main()
        {
            bool first;
            using (var mutex = new Mutex(true, @"Local\YozoraBrowser", out first))
            {
                if (!first) { MessageBox.Show("Yozora is already running."); return; }
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                try { CoreWebView2Environment.GetAvailableBrowserVersionString(); }
                catch (Exception e)
                {
                    MessageBox.Show("The Microsoft Edge WebView2 Runtime could not be loaded.\n" +
                        "Install it from https://developer.microsoft.com/microsoft-edge/webview2/\n\n" + e.Message, "Yozora");
                    return;
                }
                string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
                Application.Run(new MainForm(new Store(Path.Combine(local, "Yozora"))));
            }
        }
    }
}
