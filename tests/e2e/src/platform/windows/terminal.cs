using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

public sealed class PrivateTerminal : IDisposable
{
    const uint CreateSuspended = 0x00000004;
    const uint ExtendedStartupInfo = 0x00080000;
    const int UseStandardHandles = 0x00000100;
    const int PseudoConsoleAttribute = 0x00020016;
    const uint KillOnJobClose = 0x00002000;
    const int ExtendedJobLimits = 9;
    [StructLayout(LayoutKind.Sequential)]
    struct Coord { public short Columns, Rows; }
    [StructLayout(LayoutKind.Sequential)]
    struct Startup {
        public int Size;
        public IntPtr Reserved, Desktop, Title;
        public int X, Y, XSize, YSize, XChars, YChars, Fill, Flags;
        public short Show, ReservedSize;
        public IntPtr ReservedData, Input, Output, Error;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct StartupEx { public Startup Info; public IntPtr Attributes; }
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessInfo { public IntPtr Process, Thread; public uint ProcessId, ThreadId; }
    [StructLayout(LayoutKind.Sequential)]
    struct JobLimits {
        public long PerProcessTime, PerJobTime;
        public uint Flags;
        public UIntPtr MinWorkingSet, MaxWorkingSet;
        public uint ActiveProcesses;
        public UIntPtr Affinity;
        public uint PriorityClass, SchedulingClass;
        public ulong Reads, Writes, OtherOperations, ReadBytes, WrittenBytes, OtherBytes;
        public UIntPtr ProcessMemory, JobMemory, PeakProcessMemory, PeakJobMemory;
    }

    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool CreatePipe(out SafeFileHandle read, out SafeFileHandle write, IntPtr security, uint size);
    [DllImport("kernel32.dll")]
    static extern int CreatePseudoConsole(Coord size, SafeFileHandle input, SafeFileHandle output, uint flags, out IntPtr terminal);
    [DllImport("kernel32.dll")]
    static extern void ClosePseudoConsole(IntPtr terminal);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool InitializeProcThreadAttributeList(IntPtr list, int count, int flags, ref IntPtr size);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool UpdateProcThreadAttribute(IntPtr list, uint flags, UIntPtr attribute, IntPtr value, IntPtr size, IntPtr previous, IntPtr returnedSize);
    [DllImport("kernel32.dll")]
    static extern void DeleteProcThreadAttributeList(IntPtr list);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcessW(string application, StringBuilder command, IntPtr processAttributes, IntPtr threadAttributes, bool inherit, uint flags, IntPtr environment, string cwd, ref StartupEx startup, out ProcessInfo process);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern IntPtr CreateJobObject(IntPtr attributes, IntPtr name);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool SetInformationJobObject(IntPtr job, int type, ref JobLimits info, uint size);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern uint ResumeThread(IntPtr thread);
    [DllImport("kernel32.dll")]
    static extern bool TerminateProcess(IntPtr process, uint exitCode);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll")]
    static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
    [DllImport("kernel32.dll")]
    static extern bool GetExitCodeProcess(IntPtr process, out uint exitCode);

    FileStream input;
    readonly ManualResetEvent outputReady = new ManualResetEvent(false);
    IntPtr terminal, job, child;
    Thread drain;
    Exception outputError;
    public uint Pid { get; private set; }
    public uint? ExitCode {
        get {
            uint code;
            return child != IntPtr.Zero && WaitForSingleObject(child, 0) == 0
                && GetExitCodeProcess(child, out code) ? (uint?)code : null;
        }
    }
    static void Check(bool ok, string operation) {
        if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error(), operation);
    }

    static void AppendArgument(StringBuilder command, string argument) {
        command.Append('"');
        int slashes = 0;
        foreach (char character in argument) {
            if (character == '\\') {
                slashes++;
                continue;
            }
            if (character == '"') command.Append('\\', slashes + 1);
            command.Append('\\', slashes);
            command.Append(character);
            slashes = 0;
        }
        command.Append('\\', slashes * 2);
        command.Append('"');
    }

    public PrivateTerminal(string program, string[] arguments, string cwd, string outputPath) {
        SafeFileHandle consoleInput = null, parentInput = null, parentOutput = null, consoleOutput = null;
        IntPtr list = IntPtr.Zero;
        bool initialized = false, resumed = false;
        ProcessInfo process = new ProcessInfo();
        try {
            Check(CreatePipe(out consoleInput, out parentInput, IntPtr.Zero, 0), "input pipe");
            Check(CreatePipe(out parentOutput, out consoleOutput, IntPtr.Zero, 0), "output pipe");
            int status = CreatePseudoConsole(new Coord { Columns=120, Rows=32 }, consoleInput, consoleOutput, 0, out terminal);
            if (status != 0) Marshal.ThrowExceptionForHR(status);
            consoleInput.Dispose();
            consoleOutput.Dispose();

            var read = new FileStream(parentOutput, FileAccess.Read, 4096, false);
            var log = new FileStream(outputPath, FileMode.CreateNew, FileAccess.Write, FileShare.Read);
            parentOutput = null;
            drain = new Thread(() => {
                try {
                    using (read) using (log) {
                        byte[] buffer = new byte[4096];
                        int length;
                        while ((length=read.Read(buffer,0,buffer.Length)) != 0) {
                            log.Write(buffer,0,length);
                            log.Flush();
                            outputReady.WaitOne();
                            Console.WriteLine("output");
                        }
                    }
                } catch (Exception error) { outputError=error; }
            });
            drain.IsBackground=true;
            drain.Start();
            input = new FileStream(parentInput, FileAccess.Write, 4096, false);
            parentInput = null;

            var size = IntPtr.Zero;
            InitializeProcThreadAttributeList(IntPtr.Zero, 1, 0, ref size);
            if (size == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error(), "attribute list size");
            list = Marshal.AllocHGlobal(size);
            Check(InitializeProcThreadAttributeList(list, 1, 0, ref size), "initialize attribute list");
            initialized=true;
            Check(UpdateProcThreadAttribute(list, 0, new UIntPtr(PseudoConsoleAttribute), terminal,
                new IntPtr(IntPtr.Size), IntPtr.Zero, IntPtr.Zero), "pseudoconsole attribute");
            job = CreateJobObject(IntPtr.Zero, IntPtr.Zero);
            Check(job != IntPtr.Zero, "create private job");
            var limits = new JobLimits { Flags=KillOnJobClose };
            Check(SetInformationJobObject(job, ExtendedJobLimits, ref limits, (uint)Marshal.SizeOf(typeof(JobLimits))), "job kill on close");
            var startup = new StartupEx {
                // The controller itself has redirected handles. Null handles let
                // the attached pseudoconsole supply the child's standard I/O.
                Info = new Startup { Size=Marshal.SizeOf(typeof(StartupEx)), Flags=UseStandardHandles },
                Attributes = list
            };
            var command = new StringBuilder();
            AppendArgument(command, program);
            foreach (string argument in arguments) {
                command.Append(' ');
                AppendArgument(command, argument);
            }
            Check(CreateProcessW(program, command,
                IntPtr.Zero, IntPtr.Zero, false, ExtendedStartupInfo | CreateSuspended,
                IntPtr.Zero, cwd, ref startup, out process), "launch in private pseudoconsole");
            child=process.Process;
            Pid=process.ProcessId;
            Check(AssignProcessToJobObject(job, child), "assign process to private job");
            Check(ResumeThread(process.Thread) != 0xffffffff, "resume private process");
            resumed=true;
        } finally {
            if (!resumed && process.Process != IntPtr.Zero) TerminateProcess(process.Process, 125);
            if (process.Thread != IntPtr.Zero) CloseHandle(process.Thread);
            if (initialized) DeleteProcThreadAttributeList(list);
            if (list != IntPtr.Zero) Marshal.FreeHGlobal(list);
            if (consoleInput != null) consoleInput.Dispose();
            if (consoleOutput != null) consoleOutput.Dispose();
            if (parentInput != null) parentInput.Dispose();
            if (parentOutput != null) parentOutput.Dispose();
            if (!resumed) Dispose();
        }
    }

    public void Submit(string text) {
        if (text.IndexOfAny(new[] { '\r', '\n', '\x1b' }) >= 0) throw new ArgumentException("Expected one prompt line");
        if (ExitCode.HasValue) throw new InvalidOperationException("Pseudoconsole child has exited");
        var bytes = Encoding.UTF8.GetBytes(text + "\r");
        input.Write(bytes, 0, bytes.Length);
        input.Flush();
    }
    public void ReportOutput() { outputReady.Set(); }
    public void Dispose() {
        outputReady.Set();
        if (job != IntPtr.Zero) { CloseHandle(job); job=IntPtr.Zero; }
        bool childExited = child == IntPtr.Zero || WaitForSingleObject(child, 5000) == 0;
        if (input != null) { input.Dispose(); input=null; }
        if (terminal != IntPtr.Zero) { ClosePseudoConsole(terminal); terminal=IntPtr.Zero; }
        if (drain != null) {
            if (!drain.Join(5000)) throw new TimeoutException("Pseudoconsole output drain did not stop");
            drain=null;
        }
        outputReady.Dispose();
        if (child != IntPtr.Zero) { CloseHandle(child); child=IntPtr.Zero; }
        if (!childExited) throw new TimeoutException("Pseudoconsole child did not stop");
        if (outputError != null) throw new IOException("Pseudoconsole output drain failed", outputError);
    }
}
