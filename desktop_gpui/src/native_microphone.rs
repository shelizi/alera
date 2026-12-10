//! Windows default microphone recording, entirely in memory. No shell, file,
//! network, or OS speech service. The worker owns all WinMM driver buffers.
use std::sync::atomic::{AtomicU8,AtomicUsize,Ordering};
use std::io;
pub(super) const SAMPLE_RATE:usize=16_000;
pub(super) const MAX_SAMPLES:usize=alera_gpui_desktop::text_action_bridge::NATIVE_DICTATION_MAX_SAMPLES;
const RUNNING:u8=0;
const STOP:u8=1;
const CANCEL:u8=2;

#[derive(Default)]
pub(super) struct CaptureControl{
    command:AtomicU8,
    phase:AtomicU8,
    samples:AtomicUsize,
}
impl CaptureControl{
    pub fn stop(&self){let _=self.command.compare_exchange(RUNNING,STOP,Ordering::AcqRel,Ordering::Acquire);}
    pub fn cancel(&self){self.command.store(CANCEL,Ordering::Release);}
    pub fn cancelled(&self)->bool{self.command.load(Ordering::Acquire)==CANCEL}
    pub fn started(&self)->bool{self.phase.load(Ordering::Acquire)==1}
    pub fn samples(&self)->usize{self.samples.load(Ordering::Acquire)}
    fn running(&self)->bool{self.command.load(Ordering::Acquire)==RUNNING}
    fn mark_started(&self){self.phase.store(1,Ordering::Release);}
    fn append(&self,output:&mut Vec<i16>,samples:&[i16]){
        let n=samples.len().min(MAX_SAMPLES.saturating_sub(output.len()));
        output.extend_from_slice(&samples[..n]);
        self.samples.store(output.len(),Ordering::Release);
    }
}

pub(super) fn supported()->bool{cfg!(windows)}

pub(super) fn capture(control:&CaptureControl)->io::Result<Vec<i16>>{
    #[cfg(windows)]{windows_capture::record(control)}
    #[cfg(not(windows))]{let _=control;Err(io::Error::new(io::ErrorKind::Unsupported,"Native microphone capture is not available on this platform"))}
}

// The debug smoke uses the same stop/cancel/sample-size contract, but never
// touches the real microphone or audio device enumeration.
#[cfg(all(debug_assertions,feature="workbench-graph-smoke"))]
pub(super) fn fixture_capture(control:&CaptureControl)->io::Result<Vec<i16>>{
    control.mark_started();
    let mut output=Vec::new();
    control.append(&mut output,&[256i16;3200]);
    let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while control.running()&&std::time::Instant::now()<deadline{
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if control.cancelled(){
        output.fill(0);
        Err(io::Error::new(io::ErrorKind::Interrupted,"Recording cancelled"))
    }else{Ok(output)}
}

#[cfg(windows)]
mod windows_capture{
    use super::*;
    use std::{cell::UnsafeCell,ffi::c_void,ptr,time::{Duration,Instant}};
    const CHUNK:usize=1600;
    const BUFFERS:usize=4;
    const CALLBACK_EVENT:u32=0x0005_0000;
    const WAVE_MAPPER:u32=u32::MAX;
    const WHDR_DONE:u32=1;
    const WAIT_FAILED:u32=u32::MAX;
    type Handle=*mut c_void;
    #[repr(C,packed)]
    struct WaveFormatEx{
        tag:u16,channels:u16,rate:u32,bytes_per_sec:u32,block_align:u16,bits:u16,extra:u16,
    }
    #[repr(C)]
    struct WaveHeader{
        data:*mut i16,len:u32,recorded:u32,user:usize,flags:u32,loops:u32,next:*mut WaveHeader,reserved:usize,
    }
    #[link(name="winmm")]
    extern "system"{
        fn waveInOpen(input:*mut Handle,device:u32,format:*const WaveFormatEx,callback:usize,instance:usize,flags:u32)->u32;
        fn waveInPrepareHeader(input:Handle,header:*mut WaveHeader,size:u32)->u32;
        fn waveInAddBuffer(input:Handle,header:*mut WaveHeader,size:u32)->u32;
        fn waveInStart(input:Handle)->u32;
        fn waveInReset(input:Handle)->u32;
        fn waveInUnprepareHeader(input:Handle,header:*mut WaveHeader,size:u32)->u32;
        fn waveInClose(input:Handle)->u32;
    }
    #[link(name="kernel32")]
    extern "system"{
        fn CreateEventW(attributes:*const c_void,manual_reset:i32,initial_state:i32,name:*const u16)->Handle;
        fn WaitForSingleObject(handle:Handle,milliseconds:u32)->u32;
        fn CloseHandle(handle:Handle)->i32;
    }
    const HEADER_SIZE:u32=std::mem::size_of::<WaveHeader>() as u32;
    struct Buffer{
        data:Box<[UnsafeCell<i16>]>,
        header:Box<UnsafeCell<WaveHeader>>,
        prepared:bool,
        queued:bool,
    }
    impl Buffer{
        fn new()->Self{
            let data=(0..CHUNK).map(|_|UnsafeCell::new(0i16)).collect::<Vec<_>>().into_boxed_slice();
            let header=Box::new(UnsafeCell::new(WaveHeader{
                data:data.as_ptr().cast::<i16>() as *mut i16,len:(CHUNK*2) as u32,recorded:0,user:0,
                flags:0,loops:0,next:ptr::null_mut(),reserved:0,
            }));
            Self{data,header,prepared:false,queued:false}
        }
        // The driver owns the header/data between AddBuffer and DONE; event
        // signaling synchronizes completion. Header polling is volatile.
        fn done(&self)->bool{
            self.queued&&unsafe{ptr::read_volatile(ptr::addr_of!((*self.header.get()).flags))&WHDR_DONE!=0}
        }
        fn take(&mut self,control:&CaptureControl,output:&mut Vec<i16>)->io::Result<()>{
            let bytes=unsafe{ptr::read_volatile(ptr::addr_of!((*self.header.get()).recorded))} as usize;
            if bytes>CHUNK*2||bytes%2!=0{return Err(io::Error::other("Invalid microphone buffer size"));}
            self.queued=false;
            // No driver access to this buffer after DONE until it is queued
            // again. Copy only initialized, reported PCM and wipe consumed data.
            if !control.cancelled(){
                let samples=unsafe{std::slice::from_raw_parts(self.data.as_ptr().cast::<i16>(),bytes/2)};
                control.append(output,samples);
            }
            for sample in self.data.iter(){unsafe{sample.get().write(0);}}
            Ok(())
        }
    }
    struct Device{
        input:Handle,event:Handle,buffers:Vec<Buffer>,reset:bool,
    }
    impl Device{
        fn open()->io::Result<Self>{
            let event=unsafe{CreateEventW(ptr::null(),0,0,ptr::null())};
            if event.is_null(){return Err(io::Error::other("Could not create microphone event"));}
            let format=WaveFormatEx{tag:1,channels:1,rate:SAMPLE_RATE as u32,bytes_per_sec:(SAMPLE_RATE*2) as u32,block_align:2,bits:16,extra:0};
            let mut input=ptr::null_mut();
            let status=unsafe{waveInOpen(&mut input,WAVE_MAPPER,&format,event as usize,0,CALLBACK_EVENT)};
            if status!=0||input.is_null(){
                unsafe{CloseHandle(event);}
                return Err(io::Error::other("Default microphone unavailable or permission denied"));
            }
            Ok(Self{input,event,buffers:Vec::new(),reset:false})
        }
        fn add(&mut self,index:usize)->io::Result<()>{
            let b=&mut self.buffers[index];
            if !b.prepared{
                check(unsafe{waveInPrepareHeader(self.input,b.header.get(),HEADER_SIZE)})?;
                b.prepared=true;
            }
            check(unsafe{waveInAddBuffer(self.input,b.header.get(),HEADER_SIZE)})?;
            b.queued=true;
            Ok(())
        }
        fn finish(&mut self)->io::Result<()>{
            check(unsafe{waveInReset(self.input)})?;
            self.reset=true;
            Ok(())
        }
    }
    impl Drop for Device{
        fn drop(&mut self){
            // Stop the driver synchronously before releasing any memory.
            // On driver failure, retain buffer allocations and event rather
            // than free memory that the driver could still write into.
            if !self.reset&&unsafe{waveInReset(self.input)}!=0{
                std::mem::forget(std::mem::take(&mut self.buffers));return;
            }
            for b in &mut self.buffers{
                if b.prepared&&unsafe{waveInUnprepareHeader(self.input,b.header.get(),HEADER_SIZE)}!=0{
                    std::mem::forget(std::mem::take(&mut self.buffers));return;
                }
            }
            for b in &mut self.buffers{
                for sample in b.data.iter(){unsafe{sample.get().write(0);}}
            }
            if unsafe{waveInClose(self.input)}==0{unsafe{CloseHandle(self.event);}}
        }
    }
    fn check(code:u32)->io::Result<()>{
        if code==0{Ok(())}else{Err(io::Error::other("Microphone device operation failed"))}
    }
    pub(super) fn record(control:&CaptureControl)->io::Result<Vec<i16>>{
        if !control.running(){return Err(io::Error::new(io::ErrorKind::Interrupted,"Recording cancelled"));}
        let mut device=Device::open()?;
        for _ in 0..BUFFERS{
            device.buffers.push(Buffer::new());
            device.add(device.buffers.len()-1)?;
        }
        if !control.running(){return Err(io::Error::new(io::ErrorKind::Interrupted,"Recording cancelled"));}
        check(unsafe{waveInStart(device.input)})?;
        control.mark_started();
        let start=Instant::now();
        let mut output=Vec::with_capacity(SAMPLE_RATE*10);
        let mut index=0;
        let result=(||->io::Result<()>{
            while control.running()&&output.len()<MAX_SAMPLES&&start.elapsed()<Duration::from_secs(120){
                let event=unsafe{WaitForSingleObject(device.event,50)};
                if event==WAIT_FAILED{return Err(io::Error::other("Microphone event failed"));}
                while control.running()&&device.buffers[index].done(){
                    device.buffers[index].take(control,&mut output)?;
                    if output.len()>=MAX_SAMPLES{break;}
                    device.add(index)?;
                    index=(index+1)%BUFFERS;
                }
            }
            device.finish()?;
            // Reset returns even the partially filled final buffers. Read
            // them in original queue order, never enqueue after stopping.
            for _ in 0..BUFFERS{
                if device.buffers[index].done(){device.buffers[index].take(control,&mut output)?;}
                index=(index+1)%BUFFERS;
            }
            if control.cancelled(){return Err(io::Error::new(io::ErrorKind::Interrupted,"Recording cancelled"));}
            if output.len()<1600{return Err(io::Error::other("Recording is too short"));}
            Ok(())
        })();
        match result{Ok(())=>Ok(output),Err(error)=>{output.fill(0);Err(error)}}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn capture_control_cancel_cannot_be_reversed_and_audio_is_bounded(){
        let control=CaptureControl::default();
        control.mark_started();
        assert!(control.started());
        let mut output=vec![0i16;MAX_SAMPLES-1];
        control.append(&mut output,&[1,2,3]);
        assert_eq!(output.len(),MAX_SAMPLES);
        assert_eq!(control.samples(),MAX_SAMPLES);
        control.cancel();
        control.stop();
        assert!(control.cancelled());
        assert!(!control.running());
    }
}
