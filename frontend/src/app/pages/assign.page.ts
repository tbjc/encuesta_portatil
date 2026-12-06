import {
  Component,
  ElementRef,
  OnInit,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { ApiError, api, apiPage } from '../core/api';
import {
  assignmentStatusLabel,
  formatDate,
  isSurveyAssignable,
  statusLabel,
} from '../core/format';
import type {
  AssignmentDto,
  CreatedRespondent,
  PersonRef,
  SurveyDetail,
} from '../core/models';

@Component({
  selector: 'app-assign',
  imports: [FormsModule, RouterLink],
  templateUrl: './assign.page.html',
})
export class AssignPage implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly heading = viewChild<ElementRef<HTMLHeadingElement>>('heading');

  readonly surveyId = Number(this.route.snapshot.paramMap.get('id'));

  readonly survey = signal<SurveyDetail | null>(null);
  readonly respondents = signal<PersonRef[]>([]);
  readonly assignments = signal<AssignmentDto[]>([]);
  readonly selected = signal<number[]>([]);
  readonly filter = signal('');
  readonly loading = signal(true);
  readonly busy = signal(false);
  readonly error = signal<string | null>(null);
  readonly notice = signal<string | null>(null);
  readonly creatingRespondent = signal(false);
  readonly respondentError = signal<string | null>(null);
  readonly respondentNotice = signal<string | null>(null);

  newUsername = '';
  newDisplayName = '';
  newPassword = '';

  readonly filteredRespondents = computed(() => {
    const term = this.filter().trim().toLowerCase();
    if (!term) {
      return this.respondents();
    }
    return this.respondents().filter(
      (person) =>
        person.username.toLowerCase().includes(term) ||
        person.display_name.toLowerCase().includes(term),
    );
  });

  readonly canAssign = computed(() => {
    const survey = this.survey();
    return !!survey && isSurveyAssignable(survey.status, survey.end_at);
  });

  readonly selectedCount = computed(() => this.selected().length);

  readonly formatDate = formatDate;
  readonly assignmentStatusLabel = assignmentStatusLabel;
  readonly statusLabel = statusLabel;

  async ngOnInit(): Promise<void> {
    await this.load();
  }

  isSelected(id: number): boolean {
    return this.selected().includes(id);
  }

  toggle(id: number, checked: boolean): void {
    this.selected.update((current) =>
      checked ? [...current, id] : current.filter((value) => value !== id),
    );
  }

  async create(): Promise<void> {
    if (this.busy() || this.selectedCount() === 0) {
      return;
    }
    this.busy.set(true);
    this.error.set(null);
    this.notice.set(null);
    try {
      const created = await api<AssignmentDto[]>(
        `/surveys/${this.surveyId}/assignments`,
        {
          method: 'POST',
          body: JSON.stringify({ respondent_ids: this.selected() }),
        },
      );
      this.selected.set([]);
      this.notice.set(
        `${created.length} asignación(es) creada(s). Cada una es un intento nuevo e independiente.`,
      );
      await this.loadAssignments();
    } catch (error) {
      await this.handle(error, 'No se pudieron crear las asignaciones.');
    } finally {
      this.busy.set(false);
    }
  }

  async createRespondent(): Promise<void> {
    if (this.creatingRespondent()) {
      return;
    }
    this.respondentError.set(null);
    this.respondentNotice.set(null);

    const username = this.newUsername.trim();
    const displayName = this.newDisplayName.trim();
    if (!username || !displayName || !this.newPassword) {
      this.respondentError.set('Complete usuario, nombre visible y contraseña.');
      return;
    }

    this.creatingRespondent.set(true);
    try {
      const created = await api<CreatedRespondent>('/respondents', {
        method: 'POST',
        body: JSON.stringify({
          username,
          display_name: displayName,
          password: this.newPassword,
        }),
      });
      this.newUsername = '';
      this.newDisplayName = '';
      this.newPassword = '';
      await this.loadRespondents();
      this.selected.update((current) => [...current, created.id]);
      this.respondentNotice.set(
        `Respondedor ${created.username} creado y marcado. Deberá cambiar la contraseña al iniciar sesión.`,
      );
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }
      this.respondentError.set(
        error instanceof ApiError ? error.message : 'No se pudo crear el respondedor.',
      );
    } finally {
      this.creatingRespondent.set(false);
    }
  }

  private async load(): Promise<void> {
    this.loading.set(true);
    this.error.set(null);
    try {
      this.survey.set(await api<SurveyDetail>(`/surveys/${this.surveyId}`));
      await this.loadRespondents();
      await this.loadAssignments();
      this.focusHeading();
    } catch (error) {
      await this.handle(error, 'No se pudo cargar la encuesta.');
    } finally {
      this.loading.set(false);
    }
  }

  // shortcut: primeras 200 filas; añadir búsqueda/paginación cuando el volumen lo supere.
  private async loadRespondents(): Promise<void> {
    const page = await apiPage<PersonRef>('/respondents?limit=200&offset=0');
    this.respondents.set(page.items);
  }

  private async loadAssignments(): Promise<void> {
    const page = await apiPage<AssignmentDto>(
      `/assignments?survey_id=${this.surveyId}&limit=200&offset=0`,
    );
    this.assignments.set(page.items);
  }

  private async handle(error: unknown, fallback: string): Promise<void> {
    if (error instanceof ApiError && error.status === 401) {
      await this.router.navigate(['/login']);
      return;
    }
    this.error.set(error instanceof ApiError ? error.message : fallback);
  }

  private focusHeading(): void {
    setTimeout(() => this.heading()?.nativeElement.focus());
  }
}
