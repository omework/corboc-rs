# Corbo — Modèle de propriété

## 1. Principes fondamentaux

- Toute valeur possède un unique propriétaire actif à un instant donné.
- Le transfert de propriété est le comportement par défaut.
- Aucune duplication implicite n'est autorisée, y compris pour les types primitifs.
- Un transfert de propriété est logique et n'implique pas nécessairement un déplacement physique en mémoire.
- Le compilateur doit prouver la disponibilité et la validité d'une valeur avant toute utilisation. Si la preuve échoue, la compilation échoue.

## 2. Déclarations et affectations

Toute déclaration de variable exige une initialisation.

```corbo
let a = 42;
let b = a;
```

La propriété de la valeur est transférée à `b`. `a` devient indisponible.

Une nouvelle affectation peut rétablir la disponibilité d'une variable déplacée :

```corbo
a = 50;
```

Lorsqu'une affectation remplace une valeur encore possédée, cette dernière est automatiquement détruite avant l'installation de la nouvelle valeur.

L'auto-affectation `a = a` est interdite.

## 3. Contrats de fonctions

Les arguments sont implicitement transférés à la fonction appelée. Par défaut, la fonction peut modifier les valeurs reçues et doit les restituer à l'appelant à son retour.

| Modificateur | Modification | Restitution |
| --- | --- | --- |
| Aucun | Autorisée | Obligatoire |
| `read` | Interdite | Obligatoire |
| `retain` | Autorisée | Non requise |
| `read retain` | Interdite | Non requise |

`retain` rend le transfert définitif du point de vue de l'appelant. Celui-ci perd la propriété de la valeur.

`read` ne crée pas de référence partagée : la propriété demeure exclusive. L'interdiction de modification doit également être respectée lors des appels imbriqués.

La restitution garantit la disponibilité d'une valeur valide du type attendu. Elle n'impose pas de conserver l'identité de la valeur initiale, sous réserve des restrictions du contrat, notamment `read`.

Les valeurs retournées explicitement par une fonction sont acquises définitivement par le bloc appelant.

Les constructeurs suivent les mêmes règles que les autres fonctions : ils produisent et retournent une valeur possédée.

## 4. Blocs

Les blocs suivent les mêmes principes de transfert et de restitution que les fonctions.

- Les variables extérieures effectivement utilisées sont implicitement transférées au bloc.
- Les variables inutilisées ne sont pas transférées.
- La restitution est obligatoire par défaut.
- Les modificateurs `retain` et `read` permettent de préciser le contrat du bloc.
- Les valeurs créées localement appartiennent au bloc et sont détruites à sa sortie si elles sont encore possédées.

Les conditions, boucles et sorties anticipées ne nécessitent pas de règles de propriété spécifiques. Les garanties générales doivent être satisfaites sur tous les chemins d'exécution possibles.

## 5. Transferts partiels

Une partie d'une structure peut être transférée indépendamment du reste de la structure, par affectation directe ou via un contrat de fonction.

```corbo
let b = a.data;
process(a.config);
a.data = b;
```

Après le transfert :

- Le champ transféré devient indisponible.
- Les autres champs disponibles restent utilisables.
- La structure englobante ne peut pas être utilisée comme une valeur complète tant que son intégrité n'est pas rétablie.

Le compilateur doit prouver la restitution de chaque partie transférée avant toute utilisation exigeant une structure complète et avant sa destruction.

La restitution peut être réalisée avec une autre valeur valide du même type :

```corbo
let b = a.data;
a.data = Vector::new();
```

`b` conserve alors la propriété de l'ancienne valeur.

Les transferts partiels imbriqués ne sont pas limités en profondeur. Les contrats de fonctions permettent de déterminer les parties nécessaires à chaque opération.

Dans un contrat de fonction portant sur un type partiel, `retain` est interdit : la restitution des parties reçues est obligatoire.

### Éléments indexés

Les transferts partiels par indice statiquement déterminable sont autorisés sous réserve de preuve de validité, de disponibilité et de restitution.

Les transferts partiels par indice dynamique sont interdits pour l'instant.

## 6. Duplication

`clone()` est l'unique opération de duplication retenue à ce stade. Il n'existe pas de mécanisme `Copy` distinct ni de duplication implicite.

```corbo
let a = 42;
let b = a.clone();
```

Le clonage produit une valeur indépendante de l'originale. Il ne doit pas créer un nouveau droit d'accès à une ressource possédée par l'original.

La distinction entre copie de représentation mémoire et duplication complexe relève de l'implémentation.

Le clonage est soumis aux règles ordinaires de disponibilité : une structure incomplète ne peut pas être clonée intégralement, mais ses champs disponibles peuvent l'être.

## 7. Nettoyage et destruction

Toute valeur encore possédée par un bloc est automatiquement détruite à sa sortie. Les destructions interviennent dans l'ordre inverse des déclarations.

Chaque type dispose d'une méthode `clean()` générée par défaut par le compilateur. Son implémentation par défaut est vide et le développeur peut la redéfinir.

Le contrat de `clean()` impose toujours la restitution de `self`. `retain` est interdit.

La destruction suit les étapes suivantes :

1. Appel de `clean()` sur une valeur valide et complète.
2. Restitution de la valeur au compilateur.
3. Destruction récursive de ses champs encore possédés.
4. Libération de la mémoire, si nécessaire.

Le développeur personnalise le nettoyage ; le compilateur reste responsable de la destruction.

## 8. Branches concurrentes

La création d'une branche d'exécution concurrente respecte les mêmes contrats de propriété que les appels synchrones.

- Sans `retain`, la restitution est obligatoire.
- Avec `retain`, le transfert est définitif.
- Les valeurs transférées restent indisponibles pour la branche appelante jusqu'à leur restitution effective.

Une annotation déclarative permet d'indiquer au compilateur le point de synchronisation (`join`) afin qu'il puisse rétablir la disponibilité des valeurs restituées.

Cette annotation ne provoque pas elle-même la synchronisation et ne modifie pas le comportement du programme à l'exécution.

## 9. Ressources partagées et `unchecked`

La duplication de handles vers une même ressource est interdite dans le code soumis aux garanties ordinaires de propriété.

`unchecked` permet de sortir explicitement du cadre de ces garanties, notamment pour implémenter des abstractions telles que les mutex et les pointeurs intelligents.

Ces abstractions doivent préserver l'exclusivité de l'accès à la valeur sous-jacente. Dans le cas d'un mutex, la valeur doit être restituée avant la libération du verrou.

La responsabilité des garanties non vérifiées statiquement incombe à l'implémentation de l'abstraction.

## 10. Vérification statique

L'analyse de propriété repose sur les contrats des fonctions et sur l'analyse locale des chemins d'exécution. L'appelant n'a pas besoin d'analyser récursivement le corps des fonctions appelées pour déterminer la disponibilité de ses variables.

Le compilateur doit vérifier que chaque fonction respecte son propre contrat et que chaque utilisation satisfait les exigences de disponibilité et de validité.

Les cas particuliers découlant de ces règles constituent des cas de test du compilateur, et non de nouvelles règles de langage.

## 11. Points restant à préciser

- Le mécanisme de validation des annotations déclaratives de synchronisation : la manière dont le compilateur établit leur véracité n'a pas encore été arrêtée.
- Le nom définitif de l'opération de duplication : `clone` est retenu à ce stade, mais le vocabulaire reste ouvert.

Les exemples de cette spécification illustrent la sémantique ; ils ne constituent pas une définition définitive de la grammaire.
