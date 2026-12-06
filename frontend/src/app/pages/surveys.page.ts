import {
  Component,
  ElementRef,
  OnInit,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { Router, RouterLink } from '@angular/router';

import { ApiError, apiPage } from '../core/api';
import {
  formatDate,
  isSurveyAssignable,
  isSurveyEditable,
  isSurveyFinished,
  statusLabel,
} from '../core/format';
import type { SurveySummary } from '../core/models';

@Component({
  selector: 'app-surveys',
  imports: [RouterLink],
  templateUrl: './surveys.page.html',
})
export class SurveysPage implements OnInit {
  private readonly router = inject(Router);
  private readonly heading = viewChild<ElementRef<HTMLHeadingElement>>('heading');

  readonly pageSize = 20;
  readonly surveys = signal<SurveySummary[]>([]);
  readonly total = signal(0);
  readonly offset = signal(0);
  readonly loading = signal(true);
  readonly error = signal<string | null>(null);

  readonly pageNumber = computed(() => Math.floor(this.offset() / this.pageSize) + 1);
  readonly pageCount = computed(() =>
    Math.max(1, Math.ceil(this.total() / this.pageSize)),
  );

  readonly statusLabel = statusLabel;
  readonly formatDate = formatDate;

  async ngOnInit(): Promise<void> {
    await this.load();
  }

  isFinished(survey: SurveySummary): boolean {
    return isSurveyFinished(survey.status, survey.end_at);
  }

  isEditable(survey: SurveySummary): boolean {
    return isSurveyEditable(survey.status, survey.end_at);
  }

  isAssignable(survey: SurveySummary): boolean {
    return isSurveyAssignable(survey.status, survey.end_at);
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.error.set(null);
    try {
      const page = await apiPage<SurveySummary>(
        `/surveys?limit=${this.pageSize}&offset=${this.offset()}`,
      );
      this.surveys.set(page.items);
      this.total.set(page.total);
      this.focusHeading();
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }
      this.error.set(
        error instanceof ApiError ? error.message : 'No se pudieron cargar las encuestas.',
      );
    } finally {
      this.loading.set(false);
    }
  }

  async previous(): Promise<void> {
    if (this.offset() === 0) {
      return;
    }
    this.offset.set(Math.max(0, this.offset() - this.pageSize));
    await this.load();
  }

  async next(): Promise<void> {
    if (this.offset() + this.pageSize >= this.total()) {
      return;
    }
    this.offset.set(this.offset() + this.pageSize);
    await this.load();
  }

  private focusHeading(): void {
    setTimeout(() => this.heading()?.nativeElement.focus());
  }
}
