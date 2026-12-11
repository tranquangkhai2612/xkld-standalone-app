import type { DongDuLesson, DongDuVocabItem } from '../types/vocabulary';
import lesson1Json from '../assets/dongdu/dong-du-bai-1-vocabulary.json';
import lesson2Json from '../assets/dongdu/dong-du-bai-2-vocabulary.json';
import lesson3Json from '../assets/dongdu/dong-du-bai-3-vocabulary.json';
import lesson4Json from '../assets/dongdu/dong-du-bai-4-vocabulary.json';
import lesson5Json from '../assets/dongdu/dong-du-bai-5-vocabulary.json';
import lesson6Json from '../assets/dongdu/dong-du-bai-6-vocabulary.json';
import lesson7Json from '../assets/dongdu/dong-du-bai-7-vocabulary.json';

export const DONGDU_LESSONS: DongDuLesson[] = [
  lesson1Json as DongDuLesson,
  lesson2Json as DongDuLesson,
  lesson3Json as DongDuLesson,
  lesson4Json as DongDuLesson,
  lesson5Json as DongDuLesson,
  lesson6Json as DongDuLesson,
  lesson7Json as DongDuLesson,
];

export function getCombinedVocab(lessonNumbers: number[]): DongDuVocabItem[] {
  const active = lessonNumbers.length > 0 ? new Set(lessonNumbers) : new Set([1]);
  return DONGDU_LESSONS.filter((l) => active.has(l.metadata.lesson)).flatMap(
    (l) => l.vocabulary
  );
}
