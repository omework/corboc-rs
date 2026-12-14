# Mow — Multi Ownership

Spécification de conception de Corbo. Les exemples de signatures sont conceptuels ; ils ne fixent pas la grammaire définitive.

## 1. Objectif

`Mow<T>` est un smart pointer monothread permettant à plusieurs handles de désigner une même valeur sans la dupliquer. Il unifie le comptage de handles et le contrôle d'accès exclusif.

Plusieurs handles peuvent coexister, mais une seule acquisition de la valeur peut être active à un instant donné, y compris en lecture. Chaque handle reste soumis aux règles ordinaires de propriété de Corbo.

`Mow` est `not Send` : il ne peut pas être transféré entre threads. Aucun mutex ni compteur atomique n'est nécessaire.

## 2. Création et partage

`Mow::new()` reçoit toujours la valeur avec `retain`. La valeur est définitivement transférée au mécanisme de gestion de `Mow` ; elle n'est pas restituée à son créateur.

```corbo
let data = Data::new();
let mow1 = Mow::new(data);
let mow2 = mow1.share();
```

Après la création, `data` est indisponible. `share()` (nom illustratif) crée un nouveau handle vers la même ressource, sans cloner `T`. La duplication contrôlée du handle relève de l'implémentation interne de `Mow`, éventuellement via `unchecked`. Elle ne constitue pas un clonage ordinaire de la valeur.

Un transfert de handle ne modifie pas le nombre de handles vivants. La création d'un handle supplémentaire incrémente ce nombre.

## 3. Descriptor et indirection

Chaque handle désigne un descriptor commun, dont l'adresse reste stable pendant toute sa durée de vie.

Représentation conceptuelle :

```text
Mow<T> ──┐
Mow<T> ──┼──> Descriptor<T>
Mow<T> ──┘      count: 3
                acquired: false
                value: T
```

- `count` : nombre de handles vivants ; initialisé à 1 lors de la création.
- `acquired` : état d'acquisition exclusive de la valeur.
- `value` : ressource possédée par le descriptor.

L'adresse est encapsulée : l'API ordinaire ne permet ni de fabriquer un handle arbitraire ni de modifier son adresse. La stabilité de l'adresse ne suffit pas à elle seule : la durée de vie du descriptor doit également être garantie.

La représentation physique exacte du descriptor et de son état d'acquisition reste un détail d'implémentation.

## 4. API d'accès

### Consultation sans clonage

```corbo
mow.with(|value| {
    process(value);
});
```

`with()` acquiert exclusivement la valeur, exécute le callback, récupère la valeur par restitution automatique et termine l'acquisition. Le callback ne peut pas retenir définitivement la valeur reçue. Le handle et le descriptor doivent rester vivants pendant toute l'acquisition.

Le callback peut retourner une information indépendante, conformément aux règles ordinaires de propriété. Il ne peut pas faire échapper la valeur acquise en contournant la restitution.

### Récupération avec clonage

Une seconde API permet de récupérer une valeur indépendante, déjà clonée. Le développeur choisit explicitement cette opération lorsqu'il souhaite exploiter la valeur en dehors du callback. Elle suppose que le type concerné puisse être cloné conformément aux garanties de Corbo.

La distinction consultation/récupération est validée. Le nom et la signature exacts de l'API de récupération de `Mow` restent à fixer ; `of<T>()` est l'API de recherche typée définie pour `Error`.

## 5. Vérification statique et dynamique

Le compilateur agit comme gatekeeper : il refuse les violations qu'il peut démontrer. Lorsqu'il ne peut pas établir l'identité des ressources désignées, le contrôle dynamique garantit l'exclusivité.

```corbo
let mow1 = Mow::new(data);
let mow2 = mow1.share();

mow1.with(|a| {
    mow2.with(|b| {
        // Double acquisition de la même ressource.
    });
});
```

| Résultat de l'analyse statique | Comportement |
| --- | --- |
| Conflit d'acquisition prouvé | Rejet à la compilation |
| Absence de conflit prouvée | Acquisition autorisée ; contrôle dynamique éventuellement éliminé |
| Conflit indéterminable | Contrôle dynamique |

À l'exécution, une tentative d'acquisition alors que la ressource est déjà acquise déclenche un `failure` fatal et termine le programme. Il ne s'agit pas d'une erreur métier récupérable via `Result`.

Le caractère monothread ne dispense pas de ce contrôle : une acquisition imbriquée peut se produire dans un seul thread.

## 6. Nettoyage et destruction

Le handle suit le cycle de vie ordinaire des valeurs de Corbo. Sa destruction déclenche son `clean()`, qui décrémente le compteur du descriptor.

- Si `count > 0`, seul le handle disparaît.
- Si `count == 0`, la ressource partagée est nettoyée puis détruite, et son emplacement est récupéré selon la stratégie d'allocation.

Le nettoyage de `T` respecte le mécanisme général : appel de `clean()`, restitution, puis destruction par le mécanisme de destruction du langage. Le nettoyage de la ressource ne doit intervenir qu'une fois.

Une acquisition active maintient au moins un handle vivant. Le dernier handle ne peut donc pas disparaître pendant une acquisition valide.

Le compilateur n'a pas besoin de connaître à l'avance quel handle sera détruit en dernier.

## 7. Destruction anticipée

L'annotation facultative `#(drop: variable)` permet de déclencher explicitement la destruction d'une valeur avant sa fin de portée naturelle.

```corbo
let data = Data::new();
let mow = Mow::new(data);

process(mow);

#(drop: mow)

process(mow); // Refusé : mow ne possède plus de valeur.
```

Le compilateur déclenche le nettoyage et la destruction du handle, puis le considère indisponible. Il ne doit pas le détruire une seconde fois en fin de portée.

Si ce handle est le dernier, la ressource est également détruite. Sinon, les autres handles restent valides.

L'annotation a un effet à l'exécution. Elle est applicable aux valeurs ordinaires également, et ne doit pas être confondue avec la méthode `clean()`.

En son absence, la destruction automatique reste la règle. Le développeur n'a pas à ajouter d'annotation pour utiliser normalement `Mow`.

## 8. Allocation et durée de vie du descriptor

Le handle peut résider sur la stack indépendamment de l'emplacement de la ressource.

Le descriptor et la valeur peuvent être placés sur la stack ou dans un pool, éventuellement une datastack dédiée aux `Mow`. Le choix d'allocation ne change pas leur API.

### Allocation sur la stack

Aucun handle ne doit survivre à la stack frame qui contient son descriptor. La destruction anticipée peut aider à borner explicitement la durée de vie des handles.

- Si un dépassement de durée de vie est prouvé, l'allocation sur la stack est refusée.
- Si tous les handles disparaissent à temps de manière prouvée, aucun contrôle supplémentaire n'est nécessaire.
- Si la situation est indéterminable, un contrôle dynamique de `count == 0` doit intervenir avant l'invalidation de la mémoire de la frame. Un compteur non nul déclenche un `failure` fatal.

Ce contrôle doit couvrir toutes les sorties pertinentes de la frame, après destruction des handles locaux et avant récupération de la mémoire. Il ne doit jamais être effectué en déréférençant un descriptor déjà détruit : si le stockage est sur la stack, l'état nécessaire au contrôle doit rester accessible jusqu'à ce point.

### Allocation dans un pool

Le pool doit avoir une durée de vie suffisante pour héberger la ressource jusqu'à la disparition du dernier handle. Le compteur permet de déterminer dynamiquement le moment de sa destruction.

Si une datastack dédiée fonctionne en LIFO, la destruction logique et la récupération physique de la mémoire peuvent intervenir à des moments différents. La stratégie de réutilisation des emplacements n'est pas arrêtée.

## 9. Cas d'utilisation

- Partager une grammaire parsée entre plusieurs consumers sans la cloner ni propager des lifetimes dans leur architecture.
- Encapsuler l'acquisition et la restitution dynamiques dans les API de consultation de la chaîne causale de `Error`.

Les champs d'une structure acquièrent définitivement les handles qui leur sont affectés, conformément aux règles ordinaires d'affectation.

## 10. Limites et décisions ouvertes

Le comptage de handles ne collecte pas automatiquement les cycles : des ressources se possédant indirectement peuvent empêcher leurs compteurs d'atteindre zéro. Aucun mécanisme supplémentaire de collecte des cycles n'est spécifié pour l'instant.

Restent à préciser lors de l'implémentation :

- Les signatures et noms définitifs des opérations de partage et de récupération.
- La représentation physique du descriptor et la stratégie de choix stack/pool.
- Les modalités de récupération mémoire dans une éventuelle datastack dédiée.
- La précision de l'analyse statique des alias et l'élimination des contrôles redondants.

## 11. Synthèse

`Mow` offre plusieurs handles vers une ressource unique, avec acquisition exclusive, restitution automatique et destruction au dernier handle. Les violations démontrables sont refusées à la compilation ; les conflits indéterminables sont contrôlés à l'exécution. La destruction anticipée reste facultative.

Ces dispositions spécifient une abstraction de Corbo et son fonctionnement. Elles ne constituent pas une nouvelle liste de règles fondamentales du langage.
