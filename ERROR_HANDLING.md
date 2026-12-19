# Corbo — Gestion des erreurs

## Contrat actuel

Les erreurs sont des valeurs ordinaires de types explicitement déclarés par le
programmeur ou par un module de std. Une fonction indique son résultat, par exemple
`Result<Data, FileError>`, et construit explicitement les erreurs qu'elle retourne.
Aucun type d'erreur n'est élargi ou absorbé automatiquement.

L'absorption dans `std::Error`, la sélection implicite de `from`, la chaîne
cumulative et la promotion des résultats non publiés sont **différées**. La std ne
fournit pas encore d'enveloppe cumulative `std::Error`. Un type nommé Error ne
reçoit aucun traitement spécial. Les idées discutées sont conservées dans
[le document de conception différée](docs/design/error-absorption.md).

## Propagation et contrôle

`#(?)` s'applique à une enum de deux variants, dont un seul est annoté. Le variant
non annoté fournit le succès ; le variant annoté déclenche l'action de contrôle.
Le compilateur ne reconnaît pas ces enums par les noms Result ou Option.

```corbo
#(type:T)
#(type:E)
pub enum Result {
    Ok(T),
    #(?) Err(E)
}
```

| Forme | Action sur le variant annoté |
| --- | --- |
| `value?` | Retourner l'échec compatible avec le résultat déclaré |
| `value?.continue` | Continuer la boucle |
| `value?.break` | Quitter la boucle |
| `value?.return` | Retourner sans valeur |
| `value?.return(expression)` | Évaluer l'expression puis la retourner |

Une propagation ordinaire exige la même déclaration d'enum et les mêmes payloads
d'échec. Le type du succès peut différer : seul l'enveloppe d'échec est alors
reconstruite, en préservant le stockage et les obligations des payloads. Le succès
poursuit l'exécution sans effectuer la branche d'échec.

## Changer de type d'erreur explicitement

Le programmeur peut utiliser un match, construire une erreur déclarée et retourner
le variant d'échec correspondant. Une méthode nommée `from` reste une méthode
ordinaire, appelée explicitement ; le compilateur ne la sélectionne jamais pour `?`.
Elle n'est ni obligatoire ni une condition pour propager le même type d'erreur.

```corbo
fn load() Result<Data, FileError> {
    let result = read();
    match result {
        Result::Ok(data) => { return Result::Ok(data); },
        Result::Err(error) => { return Result::Err(FileError::from(error)); }
    }
}
```

Cet exemple suppose des déclarations et une méthode `FileError::from` compatibles.
Les contrats ordinaires s'appliquent, y compris les contraintes génériques, la
visibilité et les qualifications `retain read send`.

## Propriété, stockage et état d'implémentation

Construction, acquisition, restitution, finalisation et placement suivent les
primitives partagées. Une erreur explicite ne bénéficie d'aucune relocalisation,
allocation cachée, perte d'obligation ou dérogation au layout fini. Les résultats
utilisent les réservations appelantes existantes. Un échec de planification arrête
la compilation.

La propagation compatible, les changements de type du succès et les mappings
explicitement écrits sont couverts jusqu'à l'exécution native. Les anciens
solveurs d'ensembles restent des ressources expérimentales testées séparément ;
le driver ne produit ni enum cumulative ni conversion implicite depuis le source.
Voir [les ressources expérimentales](docs/stages/67-error-inference.md) et
[le contrat technique actuel](docs/stages/68-error-conversions.md).
