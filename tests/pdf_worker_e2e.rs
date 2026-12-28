#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod native {
    use conclave::pdf_worker::{RenderRequest, render_saved_pdf};
    use std::{
        io::{Read, Write},
        os::unix::process::ExitStatusExt,
        process::{Command, Stdio},
        sync::atomic::{AtomicBool, Ordering},
    };

    fn pdf(pages: usize, rotated: bool, huge: bool) -> Vec<u8> {
        let kids = (0..pages)
            .map(|i| format!("{} 0 R ", 3 + i * 2))
            .collect::<String>();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            format!("<< /Type /Pages /Count {pages} /Kids [{kids}] >>"),
        ];
        for i in 0..pages {
            let stream = "1 0 0 rg\n10 10 80 40 re f\n";
            let box_text = if huge {
                "0 0 10000000 10000000"
            } else {
                "0 0 100 60"
            };
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [{box_text}] /Resources << >> /Contents {} 0 R {} >>",
                4+i*2,if rotated {"/Rotate 90"}else{""}));
            objects.push(format!(
                "<< /Length {} >>\nstream\n{stream}endstream",
                stream.len()
            ));
        }
        let mut bytes = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0];
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(bytes.len());
            write!(bytes, "{} 0 obj\n{obj}\nendobj\n", i + 1).unwrap();
        }
        let xref = bytes.len();
        write!(bytes, "xref\n0 {}\n0000000000 65535 f \n", offsets.len()).unwrap();
        for offset in offsets.into_iter().skip(1) {
            writeln!(bytes, "{offset:010} 00000 n ").unwrap();
        }
        write!(
            bytes,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .unwrap();
        bytes
    }

    fn probe(mode: &str) -> ! {
        // Test-only executable entry. No such probe exists in the application.
        let mut inherited = std::fs::File::open("/dev/null").unwrap();
        let _input = std::io::stdin().lock();
        let mut output = std::io::stdout().lock();
        if conclave_pdf_sandbox::enter().is_err() {
            std::process::exit(2);
        }
        match mode {
            "safe" => {
                output.write_all(b"safe").unwrap();
                output.flush().unwrap();
            }
            "filesystem" => {
                let _ = std::fs::File::open("/dev/null");
            }
            "socket" => {
                let _ = std::net::UdpSocket::bind("127.0.0.1:0");
            }
            "exec" => {
                let _ = Command::new("/bin/true").status();
            }
            "inherited" => {
                let _ = inherited.read(&mut [0]);
            }
            "memory" => {
                assert!(
                    Vec::<u8>::new()
                        .try_reserve_exact(1024 * 1024 * 1024)
                        .is_err()
                );
                output.write_all(b"memory denied").unwrap();
                output.flush().unwrap();
            }
            "cpu" => loop {
                std::hint::spin_loop();
            },
            _ => std::process::exit(9),
        }
        std::process::exit(0)
    }

    pub fn run() {
        if let Some(code) = conclave::pdf_worker::internal_worker_entry() {
            std::process::exit(i32::from(code));
        }
        if let Some(mode) = std::env::args().nth(1) {
            probe(&mode);
        }
        for mode in [
            "safe",
            "filesystem",
            "socket",
            "exec",
            "inherited",
            "memory",
            "cpu",
        ] {
            let child = Command::new(std::env::current_exe().unwrap())
                .arg(mode)
                .env_clear()
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let result = child.wait_with_output().unwrap();
            if mode == "safe" {
                assert!(result.status.success(), "{mode}: {:?}", result.status);
                assert_eq!(result.stdout, b"safe");
            } else if mode == "memory" {
                assert!(result.status.success());
                assert_eq!(result.stdout, b"memory denied");
            } else if mode == "cpu" {
                assert!(
                    matches!(result.status.signal(), Some(9 | 24)),
                    "{mode}: {:?}",
                    result.status
                );
            } else {
                assert_eq!(
                    result.status.signal(),
                    Some(31),
                    "{mode}: {:?}",
                    result.status
                );
            }
        }
        let cancel = AtomicBool::new(false);
        let request = RenderRequest::new(0, 200, 120).unwrap();
        let source = pdf(2, false, false);
        let page = render_saved_pdf(&source, request, &cancel).unwrap();
        assert_eq!(page.page_count(), 2);
        assert_eq!(page.page_index(), 0);
        assert_eq!(page.dimensions(), (200, 120));
        assert_eq!(page.rgba().len(), 200 * 120 * 4);
        assert!(page.rgba().as_chunks::<4>().0.contains(&[255, 0, 0, 255]));
        let second =
            render_saved_pdf(&source, RenderRequest::new(1, 200, 120).unwrap(), &cancel).unwrap();
        assert_eq!(second.page_index(), 1);
        let rotated = render_saved_pdf(
            &pdf(1, true, false),
            RenderRequest::new(0, 120, 200).unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(rotated.dimensions(), (120, 200));
        assert!(
            render_saved_pdf(&source, RenderRequest::new(2, 200, 120).unwrap(), &cancel).is_err()
        );
        assert!(render_saved_pdf(&pdf(101, false, false), request, &cancel).is_err());
        assert!(render_saved_pdf(&pdf(1, false, true), request, &cancel).is_err());
        assert!(render_saved_pdf(b"%PDF-1.4\n%%EOF", request, &cancel).is_err());
        assert!(render_saved_pdf(&source[..source.len() - 10], request, &cancel).is_err());
        assert!(RenderRequest::new(0, 4096, 4096).is_err());
        cancel.store(true, Ordering::Release);
        assert!(matches!(
            render_saved_pdf(&source, request, &cancel),
            Err(conclave::Error::Cancelled)
        ));
        // The production CLI executable shares the exact early worker entry.
        // Synthetic invalid workspace settings must not be opened by it.
        let mut child = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .arg("--internal-pdf-worker")
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.as_mut().unwrap();
        input.write_all(b"CPDF\x01").unwrap();
        input
            .write_all(&(source.len() as u32).to_le_bytes())
            .unwrap();
        for n in [0u16, 200, 120] {
            input.write_all(&n.to_le_bytes()).unwrap();
        }
        input.write_all(&source).unwrap();
        drop(child.stdin.take());
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "production CLI worker: {:?}",
            result.status
        );
        assert_eq!(&result.stdout[..5], b"CPDR\x01");
        assert_eq!(result.stdout.len(), 15 + 200 * 120 * 4);
        let dirty = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .arg("--internal-pdf-worker")
            .env_clear()
            .env("CONCLAVE_DATA_PATH", "/not-a-workspace")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(dirty.status.code(), Some(2));
        assert!(dirty.stdout.is_empty());
        println!(
            "PDF worker: real sandbox probes, raster, bounds, malformed input and production CLI early entry passed"
        );
    }
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() {
    native::run();
}
