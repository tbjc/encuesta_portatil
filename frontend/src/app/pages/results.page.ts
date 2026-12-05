import {
  Component,
  ElementRef,
  OnInit,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { ApiError, api } from '../core/api';
import {
  answerText,
  formatDate,
  reportStatusLabel,
  percentage,
  statusLabel,
} from '../core/format';
import type {
  AnswerResult,
  AttemptResult,
  QuestionResult,
  ResultsResponse,
  VersionResults,
} from '../core/models';

@Component({
  selector: 'app-results',
  imports: [RouterLink],
  templateUrl: './results.page.html',
})
export class ResultsPage implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly heading = viewChild<ElementRef<HTMLHeadingElement>>('heading');

  readonly surveyId = Number(this.route.snapshot.paramMap.get('id'));
  readonly data = signal<ResultsResponse | null>(null);
  readonly loading = signal(true);
  readonly error = signal<string | null>(null);

  readonly downloadUrl = `/api/surveys/${this.surveyId}/report.xlsx`;
  readonly scopeLabel = computed(() => {
    const data = this.data();
    if (!data) {
      return '';
    }
    return data.scope === 'all'
      ? 'Todos los intentos'
      : 'Solo los intentos que usted asignó';
  });

  readonly statusLabel = statusLabel;
  readonly reportStatusLabel = reportStatusLabel;
  readonly formatDate = formatDate;
  readonly percentage = percentage;

  async ngOnInit(): Promise<void> {
    await this.load();
  }

  isChoice(question: QuestionResult): boolean {
    return question.kind === 'single_choice' || question.kind === 'multiple_choice';
  }

  questionsOf(attempt: AttemptResult): QuestionResult[] {
    return this.versionOf(attempt)?.questions ?? [];
  }

  answerTextFor(attempt: AttemptResult, question: QuestionResult): string {
    const answer: AnswerResult | undefined = attempt.answers.find(
      (item) => item.question_id === question.id,
    );
    return answerText(question, answer);
  }

  async load(): Promise<void> {
    if (!Number.isInteger(this.surveyId) || this.surveyId <= 0) {
      this.error.set('La encuesta solicitada no es válida.');
      this.loading.set(false);
      return;
    }

    this.loading.set(true);
    this.error.set(null);
    try {
      this.data.set(
        await api<ResultsResponse>(`/surveys/${this.surveyId}/results`),
      );
      setTimeout(() => this.heading()?.nativeElement.focus());
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }
      this.error.set(
        error instanceof ApiError
          ? error.message
          : 'No se pudieron cargar los resultados.',
      );
    } finally {
      this.loading.set(false);
    }
  }

  private versionOf(attempt: AttemptResult): VersionResults | undefined {
    return this.data()?.versions.find((version) => version.id === attempt.version_id);
  }
}
