use std::error::Error;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{env, thread};

use turnlilt_answer::{AnswerWorker, Surroundings};
use turnlilt_core::answers::{AnswerEvent, AnswerId, Answerer, Question, SpeakingStyle};

const PATIENCE: Duration = Duration::from_secs(130);

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let (folder, sentence, stop_after) = match arguments.as_slice() {
        [folder, sentence] => (folder, sentence, None),
        [folder, sentence, seconds] => {
            let seconds = Duration::from_secs_f64(seconds.parse()?);
            (folder, sentence, Some(seconds))
        }
        _ => return Err("usage: ask_project <folder> <question> [stop after seconds]".into()),
    };
    let copies = env::temp_dir().join("turnlilt-ask-project");
    let surroundings = Surroundings::of_this_mac().ok_or("no home folder")?;
    let worker = AnswerWorker::new(copies.clone(), surroundings)?;
    let (sink, events) = mpsc::channel();
    worker.listen(Box::new(move |event| {
        let _ = sink.send(event);
    }));
    let began = Instant::now();
    worker.ask(Question {
        id: AnswerId(1),
        folder: PathBuf::from(folder),
        sentence: sentence.as_str().into(),
        talk: Vec::new(),
        style: SpeakingStyle::Natural,
        instruction: "".into(),
    });
    if let Some(time) = stop_after {
        thread::sleep(time);
        worker.stop();
        println!("{:5.1} s  stopped", began.elapsed().as_secs_f64());
        for event in events.try_iter() {
            println!("before the stop: {event:?}");
        }
    }
    while stop_after.is_none() {
        let event = events.recv_timeout(PATIENCE)?;
        print!("{:5.1} s  ", began.elapsed().as_secs_f64());
        match event {
            AnswerEvent::Sending(_) => println!("sending"),
            AnswerEvent::Found(_, facts) => {
                println!("{:?}", facts.certainty);
                for point in &facts.points {
                    println!("  {}", point.as_str());
                }
                for proof in &facts.proofs {
                    let place = proof.file.display();
                    println!("  {place}:{}: {}", proof.line, proof.quote.as_str());
                }
            }
            AnswerEvent::Worded(_, wording) => {
                println!("{}", wording.english.as_str());
                println!("  {}", wording.vietnamese.as_str());
                break;
            }
            AnswerEvent::Failed(_, problem) => {
                println!("{problem:?}");
                break;
            }
        }
    }
    let quit = Instant::now();
    drop(worker);
    println!("quit in {} ms", quit.elapsed().as_millis());
    std::fs::remove_dir_all(copies)?;
    Ok(())
}
